//! Preview panes for the Cadence page: the Capture symbol, the Allegro footprint
//! and the 3D model of a part, drawn from exactly what the export writes.
//!
//! The parts are converted on worker threads by [`PreviewLoader`]; the panes
//! are GPUI canvases painted from the converted drawings.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex, mpsc};

use gpui_kit::*;

use crate::cadence::allegro::{DrawnPad, FootprintDrawing};
use crate::cadence::preview::{
    Camera, PartPreview, PreviewContext, SymbolDrawing, arc_points, board_scene, pad_outline,
    preview_part, render,
};
use crate::cadence::step_mesh::Mesh;
use crate::exporter::{ExportRequest, cadence_preview_context, cadence_preview_key};

// ---------------------------------------------------------------------------
// Loading

/// A part's preview with its 3D scene.
pub struct LoadedPreview {
    pub part: PartPreview,
    pub scene: Mesh,
    /// The same scene without the board, for views from below.
    pub scene_without_board: Mesh,
    pub focus: ([f32; 3], [f32; 3]),
}

pub enum PreviewState {
    Loading,
    Ready(Arc<LoadedPreview>),
    Failed(String),
}

type Message = (String, String, Result<LoadedPreview, String>);

/// The preview with its 3D scenes built.
fn loaded(part: PartPreview) -> LoadedPreview {
    let footprint = part.footprint.as_ref().ok();
    let model = part.model.as_ref().ok();
    let (scene, focus) = board_scene(footprint, model, true);
    let (scene_without_board, _) = board_scene(footprint, model, false);
    LoadedPreview {
        part,
        scene,
        scene_without_board,
        focus,
    }
}

/// Builds previews in the background, one thread per part, and keeps them until
/// the export settings change.
pub struct PreviewLoader {
    key: String,
    context: Arc<Mutex<Option<(String, Arc<PreviewContext>)>>>,
    entries: HashMap<String, PreviewState>,
    tx: mpsc::Sender<Message>,
    rx: mpsc::Receiver<Message>,
}

impl PreviewLoader {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            key: String::new(),
            context: Arc::new(Mutex::new(None)),
            entries: HashMap::new(),
            tx,
            rx,
        }
    }

    /// Forget previews made with other export settings.
    pub fn sync_settings(&mut self, req: &ExportRequest) {
        let key = cadence_preview_key(req);
        if key != self.key {
            self.key = key;
            self.entries.clear();
        }
    }

    pub fn request(&mut self, id: &str, req: &ExportRequest) {
        if self.entries.contains_key(id) {
            return;
        }
        self.entries.insert(id.to_string(), PreviewState::Loading);
        let tx = self.tx.clone();
        let key = self.key.clone();
        let context = Arc::clone(&self.context);
        let req = req.clone();
        let id = id.to_string();
        std::thread::spawn(move || {
            let result = (|| -> Result<LoadedPreview, String> {
                let context = {
                    let mut slot = context.lock().map_err(|err| err.to_string())?;
                    match &*slot {
                        Some((known, context)) if *known == key => Arc::clone(context),
                        _ => {
                            let fresh = Arc::new(cadence_preview_context(&req));
                            *slot = Some((key.clone(), Arc::clone(&fresh)));
                            fresh
                        }
                    }
                };
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|err| err.to_string())?;
                // Show the symbol and footprint while the 3D model downloads.
                let early_tx = tx.clone();
                let (early_key, early_id) = (key.clone(), id.clone());
                let part = runtime
                    .block_on(preview_part(&context, &id, move |part| {
                        let _ = early_tx.send((early_key, early_id, Ok(loaded(part))));
                    }))
                    .map_err(|err| err.to_string())?;
                Ok(loaded(part))
            })();
            let _ = tx.send((key, id, result));
        });
    }

    /// Collects finished previews; `true` when something arrived.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok((key, id, result)) = self.rx.try_recv() {
            if key != self.key {
                continue;
            }
            self.entries.insert(
                id,
                match result {
                    Ok(preview) => PreviewState::Ready(Arc::new(preview)),
                    Err(err) => PreviewState::Failed(err),
                },
            );
            changed = true;
        }
        changed
    }

    pub fn get(&self, id: &str) -> Option<&PreviewState> {
        self.entries.get(id)
    }

    pub fn forget(&mut self, id: &str) {
        self.entries.remove(id);
    }

    pub fn forget_all(&mut self) {
        self.entries.clear();
    }
}

// ---------------------------------------------------------------------------
// View state

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PreviewTab {
    Symbol,
    Footprint,
    Model,
}

/// Zoom and pan of a 2D view; double-click resets it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View2d {
    pub zoom: f32,
    pub pan: (f32, f32),
}

impl Default for View2d {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan: (0.0, 0.0),
        }
    }
}

impl View2d {
    /// Zooms by `steps` (positive = in) about `pointer`, both in window pixels.
    pub fn zoom_about(&mut self, steps: f32, pointer: (f32, f32), centre: (f32, f32)) {
        let zoom = (self.zoom * (steps * 0.003).exp()).clamp(0.2, 60.0);
        let rel = (pointer.0 - centre.0, pointer.1 - centre.1);
        self.pan = (
            rel.0 - (rel.0 - self.pan.0) * (zoom / self.zoom),
            rel.1 - (rel.1 - self.pan.1) * (zoom / self.zoom),
        );
        self.zoom = zoom;
    }
}

/// Which footprint layers are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FootprintLayers {
    pub copper: bool,
    pub mask: bool,
    pub silk: bool,
    pub assembly: bool,
    pub bound: bool,
    pub numbers: bool,
}

impl Default for FootprintLayers {
    fn default() -> Self {
        Self {
            copper: true,
            mask: true,
            silk: true,
            assembly: true,
            bound: true,
            numbers: true,
        }
    }
}

/// The last 3D image, kept until the camera, the size or the part changes.
#[derive(Default)]
pub struct ModelCache {
    key: Option<(usize, Camera, [usize; 2], usize, bool)>,
    image: Option<Arc<RenderImage>>,
}

/// Everything the preview pane keeps between frames.
pub struct PreviewUi {
    pub tab: PreviewTab,
    pub loader: PreviewLoader,
    pub symbol: View2d,
    pub footprint: View2d,
    pub layers: FootprintLayers,
    pub camera: Camera,
    pub model: Rc<RefCell<ModelCache>>,
    /// Part the views were last reset for.
    pub view_part: Option<String>,
    /// Section of a multi-part symbol shown (0 = A).
    pub section: usize,
    /// Button held and where the pointer was at the last move.
    pub drag: Option<(MouseButton, Point<Pixels>)>,
    pub hover: Option<Point<Pixels>>,
    /// Where the canvas was laid out, for zooming about the pointer.
    pub bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl PreviewUi {
    pub fn new() -> Self {
        Self {
            tab: PreviewTab::Model,
            loader: PreviewLoader::new(),
            symbol: View2d::default(),
            footprint: View2d::default(),
            layers: FootprintLayers::default(),
            camera: Camera::default(),
            model: Rc::new(RefCell::new(ModelCache::default())),
            view_part: None,
            section: 0,
            drag: None,
            hover: None,
            bounds: Rc::new(Cell::new(None)),
        }
    }

    /// Fresh views for a newly selected part.
    pub fn reset_views(&mut self) {
        self.symbol = View2d::default();
        self.footprint = View2d::default();
        self.camera = Camera::default();
        self.section = 0;
    }

    pub fn canvas_centre(&self) -> Option<(f32, f32)> {
        self.bounds.get().map(|b| {
            let c = b.center();
            (c.x.as_f32(), c.y.as_f32())
        })
    }

    /// Mouse wheel over the active view.
    pub fn scroll(&mut self, event: &ScrollWheelEvent) {
        let steps = match event.delta {
            ScrollDelta::Pixels(delta) => delta.y.as_f32(),
            ScrollDelta::Lines(delta) => delta.y * 25.0,
        };
        if steps == 0.0 {
            return;
        }
        let pointer = (event.position.x.as_f32(), event.position.y.as_f32());
        let centre = self.canvas_centre().unwrap_or(pointer);
        match self.tab {
            PreviewTab::Symbol => self.symbol.zoom_about(steps, pointer, centre),
            PreviewTab::Footprint => self.footprint.zoom_about(steps, pointer, centre),
            PreviewTab::Model => {
                self.camera.zoom = (self.camera.zoom * (steps * 0.003).exp()).clamp(0.1, 50.0);
            }
        }
    }

    pub fn mouse_down(&mut self, event: &MouseDownEvent) {
        if event.button == MouseButton::Left && event.click_count >= 2 {
            match self.tab {
                PreviewTab::Symbol => self.symbol = View2d::default(),
                PreviewTab::Footprint => self.footprint = View2d::default(),
                PreviewTab::Model => self.camera = Camera::default(),
            }
            self.drag = None;
            return;
        }
        self.drag = Some((event.button, event.position));
    }

    pub fn mouse_up(&mut self) {
        self.drag = None;
    }

    /// Pointer movement: drags pan (2D), orbit or pan (3D). `true` when the
    /// view changed or the readout needs a repaint.
    pub fn mouse_move(&mut self, event: &MouseMoveEvent) -> bool {
        self.hover = Some(event.position);
        let Some((button, last)) = self.drag else {
            return self.tab == PreviewTab::Footprint;
        };
        if event.pressed_button != Some(button) {
            self.drag = None;
            return self.tab == PreviewTab::Footprint;
        }
        let dx = (event.position.x - last.x).as_f32();
        let dy = (event.position.y - last.y).as_f32();
        self.drag = Some((button, event.position));
        let size = self
            .bounds
            .get()
            .map(|b| {
                (
                    b.size.width.as_f32().max(1.0),
                    b.size.height.as_f32().max(1.0),
                )
            })
            .unwrap_or((1.0, 1.0));
        match self.tab {
            PreviewTab::Symbol => {
                self.symbol.pan = (self.symbol.pan.0 + dx, self.symbol.pan.1 + dy);
            }
            PreviewTab::Footprint => {
                self.footprint.pan = (self.footprint.pan.0 + dx, self.footprint.pan.1 + dy);
            }
            PreviewTab::Model => {
                if button == MouseButton::Left {
                    self.camera.yaw -= dx * 0.01;
                    self.camera.pitch =
                        (self.camera.pitch + dy * 0.01).clamp(-1.55, std::f32::consts::FRAC_PI_2);
                } else {
                    self.camera.pan[0] += dx / size.0;
                    self.camera.pan[1] += dy / size.1;
                }
            }
        }
        true
    }
}

// ---------------------------------------------------------------------------
// Painting helpers

pub const COPPER_TOP: (u8, u8, u8) = (232, 182, 64);
pub const COPPER_BOTTOM: (u8, u8, u8) = (80, 140, 235);
pub const MASK: (u8, u8, u8) = (205, 90, 210);
pub const SILK: (u8, u8, u8) = (245, 245, 245);
pub const ASSEMBLY: (u8, u8, u8) = (120, 190, 255);
pub const BOUND: (u8, u8, u8) = (0, 210, 200);
pub const KEEPOUT: (u8, u8, u8) = (225, 75, 75);

pub fn color(c: (u8, u8, u8)) -> Hsla {
    rgba_of(c, 1.0)
}

fn rgba_of(c: (u8, u8, u8), alpha: f32) -> Hsla {
    Rgba {
        r: c.0 as f32 / 255.0,
        g: c.1 as f32 / 255.0,
        b: c.2 as f32 / 255.0,
        a: alpha,
    }
    .into()
}

fn gray(v: u8) -> Hsla {
    color((v, v, v))
}

fn pt(p: (f32, f32)) -> Point<Pixels> {
    point(px(p.0), px(p.1))
}

/// Painter over one canvas: the drawing primitives the egui painter offered.
struct Painter<'a> {
    window: &'a mut Window,
    cx: &'a mut App,
    font: Font,
}

impl Painter<'_> {
    fn rect_filled(&mut self, min: (f32, f32), max: (f32, f32), radius: f32, fill: Hsla) {
        let bounds = Bounds::from_corners(
            pt((min.0.min(max.0), min.1.min(max.1))),
            pt((min.0.max(max.0), min.1.max(max.1))),
        );
        self.window
            .paint_quad(gpui_kit::fill(bounds, fill).corner_radii(px(radius)));
    }

    fn polyline(&mut self, points: &[(f32, f32)], width: f32, colour: Hsla, closed: bool) {
        if points.len() < 2 {
            return;
        }
        let mut builder = PathBuilder::stroke(px(width.max(0.5)));
        builder.move_to(pt(points[0]));
        for &p in &points[1..] {
            builder.line_to(pt(p));
        }
        if closed {
            builder.close();
        }
        if let Ok(path) = builder.build() {
            self.window.paint_path(path, colour);
        }
    }

    fn dashed(&mut self, points: &[(f32, f32)], width: f32, colour: Hsla, dash: f32, gap: f32) {
        if points.len() < 2 {
            return;
        }
        let mut builder = PathBuilder::stroke(px(width)).dash_array(&[px(dash), px(gap)]);
        builder.move_to(pt(points[0]));
        for &p in &points[1..] {
            builder.line_to(pt(p));
        }
        if let Ok(path) = builder.build() {
            self.window.paint_path(path, colour);
        }
    }

    fn line(&mut self, a: (f32, f32), b: (f32, f32), width: f32, colour: Hsla) {
        self.polyline(&[a, b], width, colour, false);
    }

    fn polygon_filled(&mut self, points: &[(f32, f32)], fill: Hsla) {
        if points.len() < 3 {
            return;
        }
        let mut builder = PathBuilder::fill();
        let points: Vec<Point<Pixels>> = points.iter().map(|&p| pt(p)).collect();
        builder.add_polygon(&points, true);
        if let Ok(path) = builder.build() {
            self.window.paint_path(path, fill);
        }
    }

    fn circle_filled(&mut self, centre: (f32, f32), radius: f32, fill: Hsla) {
        let r = radius.max(0.3);
        let bounds = Bounds::from_corners(
            pt((centre.0 - r, centre.1 - r)),
            pt((centre.0 + r, centre.1 + r)),
        );
        self.window
            .paint_quad(gpui_kit::fill(bounds, fill).corner_radii(px(r)));
    }

    fn circle_stroke(&mut self, centre: (f32, f32), radius: f32, width: f32, colour: Hsla) {
        let points = ellipse_points(centre, (radius, radius), 48);
        self.polyline(&points, width, colour, true);
    }

    /// Text with `anchor` = fractions of its box (0,0 top-left .. 1,1 bottom-right)
    /// placed at `at`.
    fn text(&mut self, at: (f32, f32), anchor: (f32, f32), text: &str, size: f32, colour: Hsla) {
        if text.is_empty() {
            return;
        }
        let run = TextRun {
            len: text.len(),
            font: self.font.clone(),
            color: colour,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let size = size.max(4.0);
        let line = self.window.text_system().shape_line(
            SharedString::from(text.to_string()),
            px(size),
            std::slice::from_ref(&run),
            None,
        );
        let width = line.width().as_f32();
        let height = size * 1.25;
        let origin = pt((at.0 - width * anchor.0, at.1 - height * anchor.1));
        let _ = line.paint(
            origin,
            px(height),
            TextAlign::Left,
            None,
            self.window,
            self.cx,
        );
    }
}

impl Painter<'_> {
    /// Text running bottom to top, centred on `centre`, one upright glyph per
    /// character (GPUI cannot turn text).
    fn text_upwards(&mut self, centre: (f32, f32), text: &str, size: f32, colour: Hsla) {
        let chars: Vec<char> = text.chars().collect();
        let step = size * 0.78;
        let start = centre.1 + step * chars.len() as f32 / 2.0;
        for (i, ch) in chars.iter().enumerate() {
            let y = start - step * (i as f32 + 0.5);
            self.text((centre.0, y), (0.5, 0.5), &ch.to_string(), size, colour);
        }
    }
}

fn ellipse_points(centre: (f32, f32), radii: (f32, f32), segments: usize) -> Vec<(f32, f32)> {
    (0..segments)
        .map(|i| {
            let a = i as f32 / segments as f32 * std::f32::consts::TAU;
            (centre.0 + radii.0 * a.cos(), centre.1 + radii.1 * a.sin())
        })
        .collect()
}

/// World <-> screen mapping of a 2D view.
struct Mapper {
    origin: (f32, f32),
    centre: (f64, f64),
    scale: f32,
    /// World Y points up (Allegro) instead of down (Capture).
    y_up: bool,
}

impl Mapper {
    fn fit(rect: Bounds<Pixels>, extent: (f64, f64, f64, f64), view: &View2d, y_up: bool) -> Self {
        let (x0, y0, x1, y1) = extent;
        let w = (x1 - x0).max(1e-6) as f32;
        let h = (y1 - y0).max(1e-6) as f32;
        let base = (rect.size.width.as_f32() * 0.86 / w).min(rect.size.height.as_f32() * 0.80 / h);
        let c = rect.center();
        Self {
            origin: (c.x.as_f32() + view.pan.0, c.y.as_f32() + view.pan.1),
            centre: ((x0 + x1) / 2.0, (y0 + y1) / 2.0),
            scale: base * view.zoom,
            y_up,
        }
    }

    fn p(&self, x: f64, y: f64) -> (f32, f32) {
        let dx = (x - self.centre.0) as f32 * self.scale;
        let dy = (y - self.centre.1) as f32 * self.scale;
        (
            self.origin.0 + dx,
            if self.y_up {
                self.origin.1 - dy
            } else {
                self.origin.1 + dy
            },
        )
    }

    fn len(&self, d: f64) -> f32 {
        d as f32 * self.scale
    }

    fn world(&self, p: (f32, f32)) -> (f64, f64) {
        let dx = (p.0 - self.origin.0) / self.scale;
        let dy = (p.1 - self.origin.1) / self.scale;
        (
            self.centre.0 + dx as f64,
            self.centre.1 + if self.y_up { -dy } else { dy } as f64,
        )
    }
}

fn rect_corners(rect: Bounds<Pixels>) -> ((f32, f32), (f32, f32)) {
    let min = rect.origin;
    let max = rect.bottom_right();
    (
        (min.x.as_f32(), min.y.as_f32()),
        (max.x.as_f32(), max.y.as_f32()),
    )
}

/// A canvas that paints with `draw`, clipped to its own bounds, and records the
/// bounds it was laid out at.
pub fn preview_canvas(
    bounds_slot: Rc<Cell<Option<Bounds<Pixels>>>>,
    font: Font,
    draw: impl FnOnce(Bounds<Pixels>, &mut Window, &mut App, Font) + 'static,
) -> impl IntoElement {
    canvas(
        move |bounds, _window, _cx| {
            bounds_slot.set(Some(bounds));
        },
        move |bounds, _, window, cx| {
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                draw(bounds, window, cx, font);
            });
        },
    )
    .size_full()
}

// ---------------------------------------------------------------------------
// Capture symbol

/// Capture symbol, as OrCAD Capture shows the part.
pub fn paint_symbol(
    rect: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
    font: Font,
    drawing: &SymbolDrawing,
    view: &View2d,
) {
    let mut painter = Painter { window, cx, font };
    let (rmin, rmax) = rect_corners(rect);
    painter.rect_filled(rmin, rmax, 6.0, color((255, 255, 250)));

    let (x0, y0, x1, y1) = drawing.extent();
    let m = Mapper::fit(
        rect,
        (x0 as f64, y0 as f64, x1 as f64, y1 as f64),
        view,
        false,
    );
    let ink = color((0, 0, 160));
    let text_ink = color((20, 20, 20));
    let width = 1.6;
    let p = |x: i64, y: i64| m.p(x as f64, y as f64);

    // Capture's 0.1" grid as dots, when they are far enough apart.
    let step = m.len(10.0);
    if step > 9.0 {
        let (gx0, gy0) = m.world(rmin);
        let (gx1, gy1) = m.world(rmax);
        let (gx0, gx1) = ((gx0 / 10.0).floor() as i64, (gx1 / 10.0).ceil() as i64);
        let (gy0, gy1) = ((gy0 / 10.0).floor() as i64, (gy1 / 10.0).ceil() as i64);
        if (gx1 - gx0) * (gy1 - gy0) < 40_000 {
            for gx in gx0..=gx1 {
                for gy in gy0..=gy1 {
                    painter.circle_filled(p(gx * 10, gy * 10), 0.9, gray(200));
                }
            }
        }
    }

    for &(rx0, ry0, rx1, ry1, filled) in &drawing.rects {
        let (a, b) = (p(rx0, ry0), p(rx1, ry1));
        if filled {
            painter.rect_filled(a, b, 0.0, ink);
        }
        painter.polyline(&[a, (b.0, a.1), b, (a.0, b.1)], width, ink, true);
    }
    for &(a, b) in &drawing.lines {
        painter.line(p(a.0, a.1), p(b.0, b.1), width, ink);
    }
    for (points, filled) in &drawing.polygons {
        let points: Vec<(f32, f32)> = points.iter().map(|&(x, y)| p(x, y)).collect();
        if *filled {
            painter.polygon_filled(&points, ink);
        }
        painter.polyline(&points, width, ink, true);
    }
    for arc in &drawing.arcs {
        let points: Vec<(f32, f32)> = arc_points(arc, 48)
            .into_iter()
            .map(|(x, y)| m.p(x, y))
            .collect();
        painter.polyline(&points, width, ink, false);
    }
    for &(ex0, ey0, ex1, ey1, filled) in &drawing.ellipses {
        let (a, b) = (p(ex0, ey0), p(ex1, ey1));
        let centre = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        let radii = ((b.0 - a.0).abs() / 2.0, (b.1 - a.1).abs() / 2.0);
        let points = ellipse_points(centre, radii, 48);
        if filled {
            painter.polygon_filled(&points, ink);
        }
        painter.polyline(&points, width, ink, true);
    }
    let font_size = m.len(8.0).clamp(6.0, 42.0);
    let pin_size = m.len(6.5).clamp(5.0, 34.0);
    for (x, y, text) in &drawing.texts {
        painter.text(p(*x, *y), (0.0, 0.0), text, font_size, ink);
    }

    for pin in &drawing.pins {
        let hot = p(pin.hot.0, pin.hot.1);
        let start = p(pin.start.0, pin.start.1);
        let along = (hot.0 - start.0, hot.1 - start.1);
        let length = (along.0 * along.0 + along.1 * along.1).sqrt();
        if length < 0.5 {
            continue;
        }
        let dir = (along.0 / length, along.1 / length);
        let unit = m.len(1.0);
        let mut line_start = start;
        if pin.dot {
            let r = 3.0 * unit;
            painter.circle_stroke((start.0 + dir.0 * r, start.1 + dir.1 * r), r, width, ink);
            line_start = (start.0 + dir.0 * 2.0 * r, start.1 + dir.1 * 2.0 * r);
        }
        painter.line(line_start, hot, width, ink);
        if pin.clock {
            let perp = (-dir.1, dir.0);
            painter.polyline(
                &[
                    (start.0 + perp.0 * 3.0 * unit, start.1 + perp.1 * 3.0 * unit),
                    (start.0 - dir.0 * 5.0 * unit, start.1 - dir.1 * 5.0 * unit),
                    (start.0 - perp.0 * 3.0 * unit, start.1 - perp.1 * 3.0 * unit),
                ],
                width,
                ink,
                true,
            );
        }
        let horizontal = dir.0.abs() >= dir.1.abs();
        let mid = (start.0 + along.0 / 2.0, start.1 + along.1 / 2.0);
        if drawing.show_pin_numbers && !pin.number.is_empty() {
            if horizontal {
                painter.text(
                    (mid.0, mid.1 - unit),
                    (0.5, 1.0),
                    &pin.number,
                    pin_size,
                    text_ink,
                );
            } else {
                painter.text(
                    (mid.0 - unit, mid.1),
                    (1.0, 0.5),
                    &pin.number,
                    pin_size,
                    text_ink,
                );
            }
        }
        if drawing.show_pin_names && !pin.name.is_empty() {
            let inside = (start.0 - dir.0 * 3.0 * unit, start.1 - dir.1 * 3.0 * unit);
            let anchor = if horizontal {
                if dir.0 < 0.0 { (0.0, 0.5) } else { (1.0, 0.5) }
            } else if dir.1 < 0.0 {
                (0.5, 0.0)
            } else {
                (0.5, 1.0)
            };
            painter.text(inside, anchor, &pin.name, pin_size, text_ink);
        }
    }

    let reference = format!("{}?", drawing.reference);
    painter.text(
        p(drawing.reference_at.0, drawing.reference_at.1),
        (0.0, 0.5),
        &reference,
        font_size,
        ink,
    );
    painter.text(
        p(drawing.value_at.0, drawing.value_at.1),
        (0.0, 0.5),
        &drawing.value,
        font_size,
        ink,
    );
    painter.text(
        (rmin.0 + 10.0, rmax.1 - 8.0),
        (0.0, 1.0),
        &format!("PCB Footprint = {}", drawing.pcb_footprint),
        12.0,
        gray(90),
    );
}

// ---------------------------------------------------------------------------
// Allegro footprint

fn layer_style(layer: &str, layers: &FootprintLayers) -> Option<Hsla> {
    match layer {
        "PACKAGE GEOMETRY/SILKSCREEN_TOP" | "REF DES/SILKSCREEN_TOP" if layers.silk => {
            Some(color(SILK))
        }
        "PACKAGE GEOMETRY/SILKSCREEN_BOTTOM" if layers.silk => Some(gray(150)),
        "PACKAGE GEOMETRY/ASSEMBLY_TOP" | "REF DES/ASSEMBLY_TOP" if layers.assembly => {
            Some(color(ASSEMBLY))
        }
        "PACKAGE GEOMETRY/ASSEMBLY_BOTTOM" if layers.assembly => Some(color((70, 110, 160))),
        _ if layers.bound && layer.contains("KEEPOUT") => Some(color(KEEPOUT)),
        // Inner-layer outlines the pad generator draws over its padstacks.
        "INNER/PAD" if layers.copper => Some(color((235, 140, 60))),
        "INNER/ANTI" if layers.copper => Some(gray(150)),
        "INNER/THERMAL" if layers.copper => Some(color((110, 200, 120))),
        _ => None,
    }
}

fn grown(pad: &DrawnPad, by: f64) -> DrawnPad {
    let mut pad = pad.clone();
    pad.width += by;
    pad.height += by;
    if let Some(outline) = &mut pad.outline {
        *outline = crate::cadence::shape_pad::offset(outline, by / 2.0);
    }
    if let Some(corners) = &mut pad.corners {
        // The outline moves out by half of `by` on each side: a radius grows
        // by as much, a 45-degree chamfer's legs by (2 - sqrt 2) times that.
        let side = by / 2.0;
        corners.size = if corners.chamfer {
            corners.size + side * (2.0 - std::f64::consts::SQRT_2)
        } else {
            corners.size + side
        }
        .max(0.0);
    }
    pad
}

fn footprint_extent(fp: &FootprintDrawing) -> (f64, f64, f64, f64) {
    let mut b = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    let mut add = |x: f64, y: f64| {
        b.0 = b.0.min(x);
        b.1 = b.1.min(y);
        b.2 = b.2.max(x);
        b.3 = b.3.max(y);
    };
    for pad in &fp.pads {
        for (x, y) in pad_outline(&grown(pad, pad.mask_expansion)) {
            add(x, y);
        }
    }
    for (_, points) in &fp.shapes {
        for &(x, y) in points {
            add(x, y);
        }
    }
    for (_, _, points) in &fp.lines {
        for &(x, y) in points {
            add(x, y);
        }
    }
    for (_, _, (cx, cy), r, _) in &fp.circles {
        add(cx - r, cy - r);
        add(cx + r, cy + r);
    }
    if let Some((x0, y0, x1, y1)) = fp.place_bound {
        add(x0, y0);
        add(x1, y1);
    }
    for t in &fp.texts {
        add(t.x - t.height, t.y - t.height);
        add(t.x + t.height, t.y + t.height * 1.2);
    }
    if b.0 > b.2 {
        (-1.0, -1.0, 1.0, 1.0)
    } else {
        (b.0 - 0.3, b.1 - 0.3, b.2 + 0.3, b.3 + 0.3)
    }
}

/// Allegro footprint on a dark canvas, Allegro's axes (Y up), millimetres.
pub fn paint_footprint(
    rect: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
    font: Font,
    fp: &FootprintDrawing,
    view: &View2d,
    layers: &FootprintLayers,
    hover: Option<Point<Pixels>>,
) {
    let mut painter = Painter { window, cx, font };
    let (rmin, rmax) = rect_corners(rect);
    painter.rect_filled(rmin, rmax, 6.0, color((14, 15, 20)));
    let m = Mapper::fit(rect, footprint_extent(fp), view, true);
    let points =
        |list: &[(f64, f64)]| -> Vec<(f32, f32)> { list.iter().map(|&(x, y)| m.p(x, y)).collect() };

    // Grid: 1 mm, or 0.1 mm when zoomed in far enough; origin cross.
    let step = if m.len(0.1) > 14.0 {
        0.1
    } else if m.len(1.0) > 10.0 {
        1.0
    } else {
        5.0
    };
    let (wx0, wy1) = m.world(rmin);
    let (wx1, wy0) = m.world(rmax);
    let grid = color((30, 32, 40));
    let mut gx = (wx0 / step).floor() * step;
    while gx <= wx1 {
        painter.line(m.p(gx, wy0), m.p(gx, wy1), 1.0, grid);
        gx += step;
    }
    let mut gy = (wy0 / step).floor() * step;
    while gy <= wy1 {
        painter.line(m.p(wx0, gy), m.p(wx1, gy), 1.0, grid);
        gy += step;
    }
    let origin = m.p(0.0, 0.0);
    let axis = color((90, 90, 100));
    painter.line(
        (origin.0 - 10.0, origin.1),
        (origin.0 + 10.0, origin.1),
        1.0,
        axis,
    );
    painter.line(
        (origin.0, origin.1 - 10.0),
        (origin.0, origin.1 + 10.0),
        1.0,
        axis,
    );

    if layers.bound {
        if let Some((x0, y0, x1, y1)) = fp.place_bound {
            let corners = [
                m.p(x0, y0),
                m.p(x1, y0),
                m.p(x1, y1),
                m.p(x0, y1),
                m.p(x0, y0),
            ];
            painter.dashed(&corners, 1.0, color(BOUND), 6.0, 4.0);
        }
    }
    // Assembly first, the pads, then silkscreen on top.
    for pass_silk in [false, true] {
        for (layer, width, line) in &fp.lines {
            if layer.contains("SILKSCREEN") != pass_silk {
                continue;
            }
            if let Some(colour) = layer_style(layer, layers) {
                // Allegro lines have round ends.
                let width = m.len(*width).max(1.0);
                let line = points(line);
                if width > 2.0 {
                    for point in &line {
                        painter.circle_filled(*point, width / 2.0, colour);
                    }
                }
                painter.polyline(&line, width, colour, false);
            }
        }
        for (layer, width, (cx, cy), r, filled) in &fp.circles {
            if layer.contains("SILKSCREEN") != pass_silk {
                continue;
            }
            if let Some(colour) = layer_style(layer, layers) {
                if *filled {
                    painter.circle_filled(m.p(*cx, *cy), m.len(*r), colour);
                } else {
                    painter.circle_stroke(m.p(*cx, *cy), m.len(*r), m.len(*width).max(1.0), colour);
                }
            }
        }
        if pass_silk {
            break;
        }
        for pad in &fp.pads {
            let has_mask = pad.layers.is_empty()
                || pad
                    .layers
                    .iter()
                    .any(|(layer, _)| layer.contains("SOLDERMASK"));
            if layers.mask && has_mask {
                let outline = points(&pad_outline(&grown(pad, pad.mask_expansion)));
                painter.polyline(&outline, 1.0, color(MASK), true);
            }
            if layers.copper {
                let colour = color(if pad.bottom {
                    COPPER_BOTTOM
                } else {
                    COPPER_TOP
                });
                let outline = points(&pad_outline(pad));
                painter.polygon_filled(&outline, colour);
            }
            if let Some((dx, dy)) = pad.drill {
                let centre = m.p(pad.x, pad.y);
                let ring = if pad.plated { gray(255) } else { color(BOUND) };
                if (dx - dy).abs() < 1e-6 {
                    painter.circle_filled(centre, m.len(dx / 2.0), gray(0));
                    painter.circle_stroke(centre, m.len(dx / 2.0), 1.0, ring);
                } else {
                    let slot = DrawnPad {
                        figure: "OBLONG",
                        width: dx,
                        height: dy,
                        ..pad.clone()
                    };
                    let outline = points(&pad_outline(&slot));
                    painter.polygon_filled(&outline, gray(0));
                    painter.polyline(&outline, 1.0, ring, true);
                }
            }
        }
        if layers.copper {
            for (layer, outline) in &fp.shapes {
                let colour = match layer.as_str() {
                    "ETCH/TOP" => COPPER_TOP,
                    "ETCH/BOTTOM" => COPPER_BOTTOM,
                    _ => continue,
                };
                let outline = points(outline);
                painter.polygon_filled(&outline, rgba_of(colour, 0.6));
                painter.polyline(&outline, 1.5, color(colour), true);
            }
        }
    }
    if layers.numbers {
        for pad in &fp.pads {
            let Some(number) = &pad.number else { continue };
            let size = m.len(pad.width.min(pad.height) * 0.55).clamp(7.0, 28.0);
            painter.text(
                m.p(pad.x, pad.y),
                (0.5, 0.5),
                number,
                size,
                color((20, 20, 20)),
            );
        }
    }
    for t in &fp.texts {
        if let Some(colour) = layer_style(&t.layer, layers) {
            // Allegro text height is the capital height; a font's capitals are
            // about 0.72 of its size. Text is anchored at its baseline.
            let size = (m.len(t.height) / 0.72).max(4.0);
            if (t.rotation - 90.0).abs() < 1.0 {
                // Turned 90 degrees: the glyphs stand to the left of the
                // baseline and read upwards.
                let (bx, by) = m.p(t.x, t.y);
                painter.text_upwards((bx - m.len(t.height) / 2.0, by), &t.text, size, colour);
            } else {
                painter.text(m.p(t.x, t.y), (0.5, 0.84), &t.text, size, colour);
            }
        }
    }

    if let Some(pointer) = hover {
        let pointer = (pointer.x.as_f32(), pointer.y.as_f32());
        if pointer.0 >= rmin.0 && pointer.0 <= rmax.0 && pointer.1 >= rmin.1 && pointer.1 <= rmax.1
        {
            let (x, y) = m.world(pointer);
            painter.text(
                (rmin.0 + 10.0, rmax.1 - 8.0),
                (0.0, 1.0),
                &format!("X {x:.3}  Y {y:.3} mm"),
                12.0,
                gray(170),
            );
        }
    }
}

// ---------------------------------------------------------------------------
// 3D model

/// Software-rendered 3D view, cached until the camera, the size or the part
/// changes.
pub fn paint_model(
    rect: Bounds<Pixels>,
    window: &mut Window,
    preview: &Arc<LoadedPreview>,
    camera: &Camera,
    cache: &RefCell<ModelCache>,
    dark: bool,
    moving: bool,
) {
    let scale = window.scale_factor();
    let size = [
        ((rect.size.width.as_f32() * scale).round() as usize).clamp(16, 2400),
        ((rect.size.height.as_f32() * scale).round() as usize).clamp(16, 2400),
    ];
    let ss = if moving { 1 } else { 2 };
    let key = (Arc::as_ptr(preview) as usize, *camera, size, ss, dark);
    let mut cache = cache.borrow_mut();
    if cache.key != Some(key) || cache.image.is_none() {
        let background = if dark { [26, 28, 34] } else { [228, 232, 238] };
        // The board would hide everything from below.
        let scene = if camera.pitch < 0.0 {
            &preview.scene_without_board
        } else {
            &preview.scene
        };
        let mut pixels = render(
            scene,
            Some(preview.focus),
            camera,
            size[0],
            size[1],
            ss,
            background,
        );
        // GPUI keeps images as BGRA.
        for px in pixels.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
        if let Some(buffer) = image::RgbaImage::from_raw(size[0] as u32, size[1] as u32, pixels) {
            let image = Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
            if let Some(old) = cache.image.replace(image) {
                let _ = window.drop_image(old);
            }
            cache.key = Some(key);
        }
    }
    if let Some(image) = cache.image.clone() {
        let _ = window.paint_image(rect, rect, Corners::all(px(6.0)), image, 0, false);
    }
}
