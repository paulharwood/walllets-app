use std::sync::Arc;

use wallets_core::{Block, Document, Inline, Protocol, ViewToolkit};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

// ---------------------------------------------------------------------------
// ViewToolkit implementation — stores content from protocol calls
// ---------------------------------------------------------------------------

struct ViewContent {
    document: Option<Document>,
}

impl ViewContent {
    fn new() -> Self {
        Self { document: None }
    }

    /// Extract plain text from the document for rendering.
    /// TODO(0.7): replace with proper document layout engine.
    fn plain_text(&self) -> String {
        let Some(doc) = &self.document else {
            return String::new();
        };
        let mut out = String::new();
        if !doc.title.is_empty() {
            out.push_str(&doc.title);
            out.push_str("\n\n");
        }
        for block in &doc.blocks {
            if let Block::Paragraph(inlines) = block {
                for inline in inlines {
                    collect_inline_text(inline, &mut out);
                }
                out.push_str("\n\n");
            }
        }
        out
    }
}

fn collect_inline_text(inline: &Inline, out: &mut String) {
    match inline {
        Inline::Text(t) => out.push_str(t),
        Inline::Strong(children)
        | Inline::Emphasis(children)
        | Inline::Superscript(children)
        | Inline::Subscript(children) => {
            for child in children {
                collect_inline_text(child, out);
            }
        }
        Inline::Link { content, .. } => {
            for child in content {
                collect_inline_text(child, out);
            }
        }
        Inline::Code(t) => out.push_str(t),
    }
}

impl ViewToolkit for ViewContent {
    fn set_document(&mut self, doc: Document) {
        self.document = Some(doc);
    }
}

// ---------------------------------------------------------------------------
// Hello Protocol — the "hello world" of protocols
// ---------------------------------------------------------------------------

struct HelloProtocol;

impl Protocol for HelloProtocol {
    fn build(&self, toolkit: &mut dyn ViewToolkit) {
        toolkit.display_text("Hello World");
    }
}

// ---------------------------------------------------------------------------
// GPU + text rendering state
// ---------------------------------------------------------------------------

struct RenderState {
    window: Arc<Window>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    font_system: glyphon::FontSystem,
    swash_cache: glyphon::SwashCache,
    text_atlas: glyphon::TextAtlas,
    text_renderer: glyphon::TextRenderer,
    viewport: glyphon::Viewport,
    text_buffer: glyphon::Buffer,
}

// ---------------------------------------------------------------------------
// App — winit ApplicationHandler
// ---------------------------------------------------------------------------

struct App {
    content: ViewContent,
    render: Option<RenderState>,
}

impl App {
    fn new(protocol: &dyn Protocol) -> Self {
        let mut content = ViewContent::new();
        protocol.build(&mut content);
        Self {
            content,
            render: None,
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.render.is_some() {
            return;
        }

        let window = Arc::new(
            event_loop
                .create_window(
                    Window::default_attributes()
                        .with_title("Wallets Reader")
                        .with_inner_size(winit::dpi::LogicalSize::new(900.0, 700.0)),
                )
                .expect("failed to create window"),
        );

        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::default());
        let surface = instance.create_surface(window.clone()).unwrap();

        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            ..Default::default()
        }))
        .expect("failed to find GPU adapter");

        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor::default(),
            None,
        ))
        .expect("failed to create GPU device");

        let size = window.inner_size();
        let config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .expect("surface not supported by adapter");
        surface.configure(&device, &config);

        // Text rendering setup
        let mut font_system = glyphon::FontSystem::new();
        let swash_cache = glyphon::SwashCache::new();
        let cache = glyphon::Cache::new(&device);
        let mut text_atlas =
            glyphon::TextAtlas::new(&device, &queue, &cache, config.format);
        let text_renderer = glyphon::TextRenderer::new(
            &mut text_atlas,
            &device,
            wgpu::MultisampleState::default(),
            None,
        );
        let viewport = glyphon::Viewport::new(&device, &cache);

        // Create text buffer with content from the protocol
        let mut text_buffer =
            glyphon::Buffer::new(&mut font_system, glyphon::Metrics::new(32.0, 40.0));
        text_buffer.set_size(
            &mut font_system,
            Some(size.width as f32 - 100.0),
            Some(size.height as f32 - 100.0),
        );
        let display_text = self.content.plain_text();
        text_buffer.set_text(
            &mut font_system,
            &display_text,
            glyphon::Attrs::new().family(glyphon::Family::SansSerif),
            glyphon::Shaping::Advanced,
        );
        text_buffer.shape_until_scroll(&mut font_system, false);

        self.render = Some(RenderState {
            window,
            device,
            queue,
            surface,
            config,
            font_system,
            swash_cache,
            text_atlas,
            text_renderer,
            viewport,
            text_buffer,
        });
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        let Some(render) = &mut self.render else {
            return;
        };

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),

            WindowEvent::Resized(new_size) => {
                render.config.width = new_size.width.max(1);
                render.config.height = new_size.height.max(1);
                render.surface.configure(&render.device, &render.config);
                render.text_buffer.set_size(
                    &mut render.font_system,
                    Some(new_size.width as f32 - 100.0),
                    Some(new_size.height as f32 - 100.0),
                );
                render.window.request_redraw();
            }

            WindowEvent::RedrawRequested => {
                render.viewport.update(
                    &render.queue,
                    glyphon::Resolution {
                        width: render.config.width,
                        height: render.config.height,
                    },
                );

                render
                    .text_renderer
                    .prepare(
                        &render.device,
                        &render.queue,
                        &mut render.font_system,
                        &mut render.text_atlas,
                        &render.viewport,
                        [glyphon::TextArea {
                            buffer: &render.text_buffer,
                            left: 50.0,
                            top: 50.0,
                            scale: 1.0,
                            bounds: glyphon::TextBounds {
                                left: 0,
                                top: 0,
                                right: render.config.width as i32,
                                bottom: render.config.height as i32,
                            },
                            default_color: glyphon::Color::rgb(0, 0, 0),
                            custom_glyphs: &[],
                        }],
                        &mut render.swash_cache,
                    )
                    .unwrap();

                let frame = render.surface.get_current_texture().unwrap();
                let view = frame
                    .texture
                    .create_view(&wgpu::TextureViewDescriptor::default());

                let mut encoder = render
                    .device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());

                {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: None,
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &view,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        ..Default::default()
                    });

                    render
                        .text_renderer
                        .render(&render.text_atlas, &render.viewport, &mut pass)
                        .unwrap();
                }

                render.queue.submit(Some(encoder.finish()));
                frame.present();
                render.text_atlas.trim();
            }

            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

#[tokio::main]
async fn main() {
    let protocol = HelloProtocol;
    let mut app = App::new(&protocol);

    let event_loop = EventLoop::new().expect("failed to create event loop");
    event_loop.set_control_flow(ControlFlow::Wait);
    event_loop.run_app(&mut app).expect("event loop error");
}
