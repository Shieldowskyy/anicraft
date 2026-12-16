//! Pen tablet input through `craft-tablet`: a pen's pressure reaches Brush strokes on the stage,
//! a mouse stroke carries no leaked pen pressure, and Wayland tablet-v2 tool events drive pointer
//! motion, tip contact, pressure and barrel buttons.

use crate::app::{App, Tool};
use anicraft_engine::doc::Document;
use anicraft_engine::geom::{Rect as GeomRect, Vec2};
use craft_tablet::wayland::pointer::{Action, BTN_STYLUS, Button, Tool as WaylandTool, ToolEvent};
use egui::{Event, Modifiers, PointerButton, Pos2, Rect, vec2};

/// Runs one horizontal Brush stroke across a fresh document with `pen_force` set on each frame
/// as `craft_tablet::egui::Tablet::raw_input_hook` sets it, returning the mid-drag sample
/// pressures and the painted stroke's bounding-box height in stage units.
fn stroke_with_force(force: Option<f32>) -> (Vec<Option<f32>>, f32) {
    let ctx = egui::Context::default();
    let mut app = App::with_context(&ctx, anicraft_engine::Session::new(Document::default()), Some(std::path::PathBuf::from("unused.png")));
    app.tool = Tool::Brush;
    app.brush.size = 40.0;
    app.brush.pressure_size = true;
    app.brush.velocity = false;
    let mut t = 0.0;
    let mut run = |app: &mut App, events: Vec<Event>| {
        t += 0.02;
        craft_tablet::egui::set_pen_force(&ctx, force);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0))),
            time: Some(t),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| app.frame(ui));
        out.textures_delta.clear();
    };
    for _ in 0..3 {
        run(&mut app, Vec::new());
    }
    let stage_to_screen = |app: &App, p: Vec2| -> Pos2 {
        let size = vec2(app.s.doc.stage.width as f32, app.s.doc.stage.height as f32);
        let origin = app.stage_cache.canvas.center() + app.view.pan - size * app.view.zoom * 0.5;
        origin + vec2(p.x, p.y) * app.view.zoom
    };
    let a = stage_to_screen(&app, Vec2::new(120.0, 200.0));
    let b = stage_to_screen(&app, Vec2::new(420.0, 200.0));
    run(&mut app, vec![Event::PointerMoved(a)]);
    run(&mut app, vec![Event::PointerButton { pos: a, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }]);
    for step in 1..=6 {
        let pos = a + (b - a) * (step as f32 / 6.0);
        run(&mut app, vec![Event::PointerMoved(pos)]);
    }
    let pressures: Vec<Option<f32>> = app.brush_samples.iter().map(|(_, p)| *p).collect();
    run(&mut app, vec![Event::PointerButton { pos: b, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }]);
    for _ in 0..2 {
        run(&mut app, Vec::new());
    }
    let bounds = app
        .s
        .display_list()
        .items
        .iter()
        .fold(GeomRect::EMPTY, |r, item| r.union(&item.path.bounds().transformed(&item.transform)));
    (pressures, bounds.height())
}

#[test]
fn a_pens_pressure_reaches_the_brush_stroke_and_a_mouse_paints_without_it() {
    let (light_samples, light_h) = stroke_with_force(Some(0.15));
    let (firm_samples, firm_h) = stroke_with_force(Some(0.95));
    let (mouse_samples, mouse_h) = stroke_with_force(None);

    assert!(!light_samples.is_empty() && light_samples.iter().all(|p| p.is_some_and(|v| v < 0.5)), "light pen samples: {light_samples:?}");
    assert!(!firm_samples.is_empty() && firm_samples.iter().all(|p| p.is_some_and(|v| v > 0.5)), "firm pen samples: {firm_samples:?}");
    assert!(!mouse_samples.is_empty() && mouse_samples.iter().all(Option::is_none), "mouse samples with Velocity off must carry no pen pressure: {mouse_samples:?}");

    assert!(light_h > 0.0 && firm_h > light_h * 1.5, "a firm stroke ({firm_h}) paints wider than a light stroke ({light_h})");
    assert!(mouse_h > light_h * 1.5, "a mouse stroke ({mouse_h}) paints at full width, wider than a light pen stroke ({light_h})");
}

#[test]
fn wayland_tablet_frames_map_motion_contact_pressure_and_barrel_buttons() {
    let mut tool = WaylandTool::default();
    let mut actions = Vec::new();
    let mut push = |ev: ToolEvent| actions.extend(tool.handle(ev));

    push(ToolEvent::HasPressure);
    push(ToolEvent::ProximityIn { on_window: true });
    push(ToolEvent::Motion { x: 140.0, y: 210.0 });
    push(ToolEvent::Down);
    push(ToolEvent::Pressure(16_384));
    push(ToolEvent::Frame);

    push(ToolEvent::Motion { x: 260.0, y: 210.0 });
    push(ToolEvent::Pressure(58_982));
    push(ToolEvent::Button { code: BTN_STYLUS, pressed: true });
    push(ToolEvent::Frame);

    push(ToolEvent::Button { code: BTN_STYLUS, pressed: false });
    push(ToolEvent::Up);
    push(ToolEvent::ProximityOut);
    push(ToolEvent::Frame);

    let pressures: Vec<f32> = actions
        .iter()
        .filter_map(|a| match a {
            Action::Move { sample, .. } => Some(sample.pressure),
            _ => None,
        })
        .collect();
    assert_eq!(pressures.len(), 2, "{actions:?}");
    assert!(pressures[0] > 0.2 && pressures[0] < 0.3 && pressures[1] > 0.85, "normalized Wayland pressures: {pressures:?}");
    assert!(actions.contains(&Action::Button { button: Button::Primary, pressed: true }));
    assert!(actions.contains(&Action::Button { button: Button::Secondary, pressed: true }), "first barrel button acts as right-click");
    assert!(actions.contains(&Action::Button { button: Button::Primary, pressed: false }));
    assert_eq!(actions.last(), Some(&Action::Leave));
}
