use konsole::Spiel;
use pudding_core::app::MAX_MESH_VERTICES;
use pudding_core::campaign::Difficulty;
use pudding_core::gfx::{set_logical_h, set_logical_w};
use pudding_core::present::Layout;
use pudding_core::render::{Scratch, Target};

#[test]
fn pudding_touch_raster_matches_native_aspect_ratio() {
    set_logical_w(320);
    set_logical_h(200);
    let mut app = konsole::pudding::neu(None);
    app.native_scale = 4;
    assert_eq!(Spiel::render_size(&app), (1280, 800));
    assert_eq!(Spiel::touch_raster(&app), (320, 200));
    app.start_chapter(0, Difficulty::Easy);
    app.touch_always = true;
    let (w, h) = Spiel::render_size(&app);
    let (mut reference, mut depth) = (vec![0; w * h], vec![0; w * h]);
    app.render_full(&mut Target::new(&mut reference, &mut depth, w, h));
    app.begin_frame(w, h);
    let layout = Layout::new(w, h, h, w, false);
    let mut image = vec![0; w * h];
    let mut scratch = Scratch::with_capacity(MAX_MESH_VERTICES);
    for k in 0..layout.strips() {
        let (y0, y1) = layout.strip(k);
        let mut target = Target { color: &mut image[y0 * w..y1 * w], depth: &mut depth[y0 * w..y1 * w], w, h, row0: y0 };
        app.render_band(&mut scratch, &mut target);
    }
    assert_eq!(image, reference);
    assert!(image.iter().any(|&p| p != image[0]));
}
