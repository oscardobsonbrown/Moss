use super::*;

fn open_gallery_layout(rt: &mut Runtime<State>) {
    click(rt, "db-view-settings");
    rt.frame(0.5);
    click(rt, "view-layout");
    rt.frame(0.5);
}

#[test]
fn gallery_shows_and_updates_page_covers() {
    let (mut rt, path) = database_runtime(4);
    rt.state.create_inline(Default::default(), false);
    assert!(rt.state.finish_cell(false));
    rt.state.open_record(0);
    let peek = rt.state.record_peek.as_ref().unwrap();
    let record_id = peek.record.id.clone();
    let page = peek.page.clone();
    rt.state.open_page_cover(&page, "cover-test");
    let cover = moss_core::PageCover::Color {
        color: "#b8c5d6".into(),
    };
    rt.state.set_cover_draft(Some(cover.clone()));
    assert_eq!(
        rt.state.tab().unwrap().gallery_covers.get(&record_id),
        Some(&cover)
    );
    assert!(rt.state.close_peek());
    rt.invalidate();
    rt.frame(1. / 120.);
    let preview = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("gallery-preview-0"))
        .unwrap();
    assert_eq!(preview.fill.r, rune::color::srgb_decode(184. / 255.));
    assert_eq!(preview.fill.g, rune::color::srgb_decode(197. / 255.));
    open_gallery_layout(&mut rt);
    click(&mut rt, "gallery-preview-page_cover");
    assert_eq!(
        rt.state.tab().unwrap().database.as_ref().unwrap().views[4].config["gallery_preview"],
        "page_cover"
    );
    rt.state.query_records();
    assert_eq!(
        rt.state.tab().unwrap().gallery_covers.get(&record_id),
        Some(&cover)
    );
    rt.state.open_record(0);
    let page = rt.state.record_peek.as_ref().unwrap().page.clone();
    rt.state.open_page_cover(&page, "cover-test");
    rt.state.set_cover_draft(None);
    assert!(
        !rt.state
            .tab()
            .unwrap()
            .gallery_covers
            .contains_key(&record_id)
    );
    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn gallery_loads_visible_image_covers() {
    use std::{
        sync::Arc,
        time::{Duration, Instant},
    };
    let (mut rt, path) = database_runtime(4);
    rt.state.page_cover.set_waker(Arc::new(|| {}));
    rt.poll = Some(crate::poll);
    rt.state.create_inline(Default::default(), false);
    assert!(rt.state.finish_cell(false));
    rt.state.open_record(0);
    let page = rt.state.record_peek.as_ref().unwrap().page.clone();
    let png = [
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 2,
        0, 0, 0, 144, 119, 83, 222, 0, 0, 0, 12, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 0, 0,
        3, 1, 1, 0, 201, 254, 146, 239, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];
    let asset = rt.state.store.import_cover_image(&png).unwrap();
    rt.state.open_page_cover(&page, "cover-test");
    rt.state
        .set_cover_draft(Some(moss_core::PageCover::image(asset.clone(), 0.5)));
    assert!(rt.state.close_peek());
    rt.invalidate();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        rt.invalidate();
        rt.frame(1. / 60.);
        if rt.find("gallery-cover-image-0").is_some() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "image cover did not load: errors={:?}, images={}, drawn={:?}, viewport={:?}, covers={:?}",
            rt.state.page_cover.image_errors,
            rt.state.page_cover.images.len(),
            rt.state.page_cover.gallery_covers,
            rt.state.page_cover.gallery_viewport,
            rt.state.tab().unwrap().gallery_covers
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(rt.state.page_cover.images.contains_key(&asset));
    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn gallery_settings_persist_and_cards_wrap_to_available_width() {
    let (mut rt, path) = database_runtime(4);
    for name in [
        "One",
        "A much longer title that must wrap onto more than one line in a small gallery card",
        "Three",
        "Four",
    ] {
        rt.state.create_inline(Default::default(), false);
        rt.state.cell.replace_text(name);
        assert!(rt.state.finish_cell(false));
    }
    rt.invalidate();
    rt.frame(1. / 120.);
    let first = rt.presented("record-card-0").unwrap().0;
    let third = rt.presented("record-card-2").unwrap().0;
    assert!((first[2] - 346.).abs() < 1.);
    assert!(
        third[1] > first[1],
        "medium cards should wrap: {first:?} {third:?}"
    );
    open_gallery_layout(&mut rt);
    click(&mut rt, "gallery-size-large");
    assert!((rt.presented("record-card-0").unwrap().0[2] - 460.).abs() < 1.);
    click(&mut rt, "gallery-size-small");
    let first = rt.presented("record-card-0").unwrap().0;
    let third = rt.presented("record-card-2").unwrap().0;
    assert!((first[2] - 220.).abs() < 1.);
    assert!(
        (first[1] - third[1]).abs() < 1.,
        "small cards should fit: {first:?} {third:?}"
    );
    assert!(rt.presented("gallery-title-1").unwrap().0[3] > 20.);
    rt.set_viewport((850., 1000.), 1.);
    rt.frame(1. / 120.);
    let first = rt.presented("record-card-0").unwrap().0;
    let third = rt.presented("record-card-2").unwrap().0;
    assert!(
        third[1] > first[1],
        "narrow viewport should wrap: {first:?} {third:?}"
    );
    rt.set_viewport((1440., 1000.), 1.);
    rt.frame(1. / 120.);
    let heights_with_preview: std::collections::BTreeMap<_, _> = rt
        .state
        .tab()
        .unwrap()
        .records
        .iter()
        .enumerate()
        .map(|(index, record)| {
            (
                record.id.clone(),
                rt.presented(&format!("record-card-{index}")).unwrap().0[3],
            )
        })
        .collect();
    click(&mut rt, "gallery-preview-none");
    click(&mut rt, "gallery-limit-10");
    for (index, record) in rt.state.tab().unwrap().records.iter().enumerate() {
        let before = heights_with_preview[&record.id];
        let after = rt.presented(&format!("record-card-{index}")).unwrap().0[3];
        assert!(
            (before - after - 125.).abs() < 1.,
            "{}: {before} -> {after}",
            record.title
        );
    }
    let db_id = rt
        .state
        .tab()
        .unwrap()
        .database
        .as_ref()
        .unwrap()
        .id
        .clone();
    let db = rt.state.store.get_database(&db_id).unwrap().unwrap();
    let view = &db.views[4];
    assert_eq!(view.config["gallery_card_size"], "small");
    assert_eq!(view.config["gallery_preview"], "none");
    assert_eq!(view.config["load_limit"], 10);
    rt.state.view_management = None;
    rt.invalidate();
    rt.frame(1. / 120.);
    click(&mut rt, "gallery-new");
    assert!(matches!(
        rt.state.record_peek.as_ref().unwrap().mode,
        state::PeekMode::Center
    ));
    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn gallery_load_limit_pages_without_skipping_records() {
    let (mut rt, path) = database_runtime(4);
    let db_id = rt
        .state
        .tab()
        .unwrap()
        .database
        .as_ref()
        .unwrap()
        .id
        .clone();
    for i in 0..56 {
        rt.state
            .store
            .create_record(&db_id, &format!("Row {i:02}"), &Default::default())
            .unwrap();
    }
    rt.state.query_records();
    assert_eq!(rt.state.tab().unwrap().records.len(), 50);
    rt.invalidate();
    rt.frame(1. / 120.);
    open_gallery_layout(&mut rt);
    click(&mut rt, "gallery-limit-10");
    assert_eq!(rt.state.tab().unwrap().records.len(), 10);
    let first: Vec<_> = rt
        .state
        .tab()
        .unwrap()
        .records
        .iter()
        .map(|r| r.id.clone())
        .collect();
    rt.state.view_management = None;
    rt.invalidate();
    rt.frame(1. / 120.);
    click(&mut rt, "db-next");
    assert_eq!(rt.state.tab().unwrap().offset, 10);
    let second: Vec<_> = rt
        .state
        .tab()
        .unwrap()
        .records
        .iter()
        .map(|r| r.id.clone())
        .collect();
    assert_eq!(second.len(), 10);
    assert!(second.iter().all(|id| !first.contains(id)));
    click(&mut rt, "db-previous");
    assert_eq!(rt.state.tab().unwrap().offset, 0);
    assert_eq!(
        rt.state
            .tab()
            .unwrap()
            .records
            .iter()
            .map(|r| r.id.clone())
            .collect::<Vec<_>>(),
        first
    );
    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn gallery_page_preview_loads_and_updates_after_peek_save() {
    let (mut rt, path) = database_runtime(4);
    rt.state.create_inline(Default::default(), false);
    rt.state.cell.replace_text("Fixture item");
    assert!(rt.state.finish_cell(false));
    rt.state.open_record(0);
    let record = rt.state.record_peek.as_ref().unwrap().record.clone();
    let page_id = rt.state.record_peek.as_ref().unwrap().page.id.clone();
    assert!(rt.state.close_peek());
    let blocks = vec![moss_core::Block::paragraph(
        &page_id,
        "First line\nSecond line",
        0,
    )];
    rt.state.store.save_blocks(&page_id, &blocks).unwrap();
    rt.state.query_records();
    assert_eq!(
        rt.state
            .tab()
            .unwrap()
            .gallery_previews
            .get(&record.id)
            .unwrap(),
        "First line\nSecond line"
    );
    rt.state.open_record(0);
    rt.state.record_peek.as_mut().unwrap().blocks[0]
        .edit
        .replace_text("Updated preview");
    rt.state.save_peek_blocks();
    assert_eq!(
        rt.state
            .tab()
            .unwrap()
            .gallery_previews
            .get(&record.id)
            .unwrap(),
        "Updated preview"
    );
    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn table_search_keeps_saved_view_filter() {
    let (mut rt, path) = database_runtime(0);
    let db_id = rt
        .state
        .tab()
        .unwrap()
        .database
        .as_ref()
        .unwrap()
        .id
        .clone();
    let status = rt
        .state
        .tab()
        .unwrap()
        .database
        .as_ref()
        .unwrap()
        .properties
        .iter()
        .find(|p| p.kind == PropertyKind::Status)
        .unwrap()
        .id
        .clone();
    for (name, value) in [
        ("Match one", "Done"),
        ("Match two", "Not started"),
        ("Other", "Done"),
    ] {
        rt.state
            .store
            .create_record(
                &db_id,
                name,
                &std::collections::BTreeMap::from([(status.clone(), json!(value))]),
            )
            .unwrap();
    }
    let tab = &mut rt.state.tabs[rt.state.active];
    tab.database.as_mut().unwrap().views[0].query.filter = Some(FilterExpr::Rule(FilterRule {
        property_id: status,
        op: FilterOp::Eq,
        value: json!("Done"),
    }));
    rt.state.filter.replace_text("Match");
    assert!(rt.state.query_records());
    let records = &rt.state.tab().unwrap().records;
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].title, "Match one");
    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn paging_does_not_offer_empty_next_or_change_offset_on_failure() {
    let (mut rt, path) = database_runtime(4);
    let db_id = rt
        .state
        .tab()
        .unwrap()
        .database
        .as_ref()
        .unwrap()
        .id
        .clone();
    for i in 0..20 {
        rt.state
            .store
            .create_record(&db_id, &format!("Row {i:02}"), &Default::default())
            .unwrap();
    }
    rt.state.tabs[rt.state.active]
        .database
        .as_mut()
        .unwrap()
        .views[4]
        .config["load_limit"] = json!(10);
    assert!(rt.state.query_records());
    rt.invalidate();
    rt.frame(1. / 120.);
    assert!(rt.find("db-next").is_some());
    click(&mut rt, "db-next");
    assert_eq!(rt.state.tab().unwrap().offset, 10);
    assert_eq!(rt.state.tab().unwrap().records.len(), 10);
    assert!(rt.find("db-next").is_none());
    let ids: Vec<_> = rt
        .state
        .tab()
        .unwrap()
        .records
        .iter()
        .map(|r| r.id.clone())
        .collect();
    rt.state.tabs[rt.state.active]
        .database
        .as_mut()
        .unwrap()
        .views[4]
        .query
        .filter = Some(FilterExpr::Rule(FilterRule {
        property_id: "missing".into(),
        op: FilterOp::Eq,
        value: json!("x"),
    }));
    rt.state.move_record_page(0);
    assert_eq!(rt.state.tab().unwrap().offset, 10);
    assert_eq!(
        rt.state
            .tab()
            .unwrap()
            .records
            .iter()
            .map(|r| r.id.clone())
            .collect::<Vec<_>>(),
        ids
    );
    assert!(rt.state.error.is_some());
    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn picker_target_survives_a_previous_cell_blur() {
    let (mut rt, path) = database_runtime(0);
    rt.state.create_inline(Default::default(), false);
    assert!(rt.state.finish_cell(false));
    let tab = rt.state.tab().unwrap();
    let id = tab.records[0].id.clone();
    let status = tab
        .database
        .as_ref()
        .unwrap()
        .properties
        .iter()
        .find(|p| p.kind == PropertyKind::Status)
        .unwrap()
        .id
        .clone();
    rt.state.open_property_picker(&id, &status);
    rt.state.cell.focused = false;
    rt.frame(1. / 120.);
    assert!(rt.state.editing_cell.is_some());
    assert!(rt.state.choose_property_value("In progress"));
    assert_eq!(
        rt.state.store.get_record(&id).unwrap().unwrap().values[&status],
        "In progress"
    );
    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn gallery_preview_tracks_full_page_edits_and_preserves_dirty_tab() {
    let (mut rt, path) = database_runtime(4);
    let gallery_tab = rt.state.active;
    rt.state.create_inline(Default::default(), false);
    assert!(rt.state.finish_cell(false));
    rt.state.open_record(0);
    let id = rt.state.record_peek.as_ref().unwrap().record.id.clone();
    rt.state.expand_peek();
    let page_tab = rt.state.active;
    assert_ne!(page_tab, gallery_tab);
    rt.state.tabs[page_tab].blocks[0]
        .edit
        .replace_text("From full page");
    rt.state.save_blocks();
    assert_eq!(
        rt.state.tabs[gallery_tab]
            .gallery_previews
            .get(&id)
            .map(String::as_str),
        Some("From full page")
    );
    rt.state.active = gallery_tab;
    rt.state.open_record(0);
    rt.state.tabs[page_tab].blocks[0]
        .edit
        .replace_text("Unsaved draft");
    rt.state.tabs[page_tab].dirty_blocks = true;
    rt.state.record_peek.as_mut().unwrap().blocks[0]
        .edit
        .replace_text("Peek saved");
    rt.state.save_peek_blocks();
    assert_eq!(rt.state.tabs[page_tab].blocks[0].edit.text, "Unsaved draft");
    assert!(rt.state.tabs[page_tab].dirty_blocks);
    assert_eq!(
        rt.state.tabs[gallery_tab]
            .gallery_previews
            .get(&id)
            .map(String::as_str),
        Some("Peek saved")
    );
    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn cover_banners_clip_rounded_corners_and_support_fit_and_focal_controls() {
    use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
    use std::sync::Arc;

    let gpu = Gpu::headless();
    let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
    let (mut rt, path) = database_runtime(4);
    rt.state.prefs.dark = Some(false);
    rt.state.create_inline(Default::default(), false);
    rt.state.cell.replace_text("Tall Portrait Book");
    assert!(rt.state.finish_cell(false));

    // Create a tall 250x400 bright red PNG via Rune's write_png so it imports cleanly.
    let tmp_png = path.join("portrait.png");
    rune::render::write_png(&tmp_png, 250, 400, &[220, 30, 30, 255].repeat(250 * 400)).unwrap();
    let bytes = std::fs::read(&tmp_png).unwrap();
    let asset = rt.state.store.import_cover_image(&bytes).unwrap();
    let img = rune::ImageCache::new(Arc::new(|| {})).load(bytes);
    img.wait().unwrap();
    rt.state.page_cover.images.insert(asset.clone(), img);

    rt.state.open_record(0);
    let page_id = rt.state.record_peek.as_ref().unwrap().page.id.clone();
    let ws = rt.state.workspace.id.clone();
    rt.state
        .store
        .set_page_cover_if_unchanged(
            &ws,
            &page_id,
            &None,
            Some(moss_core::PageCover::image(asset.clone(), 0.5)),
        )
        .unwrap();
    assert!(rt.state.close_peek());
    rt.state.query_records();

    let render = |rt: &mut Runtime<State>, renderer: &mut Renderer, t: f64| -> Vec<u8> {
        rt.invalidate();
        rt.frame(t);
        rt.frame(t + 1.0);
        let px = (1440u32, 1000u32);
        let target = Offscreen::with_format(&gpu.device, px.0, px.1, OFFSCREEN_FORMAT);
        renderer.upload_images(&gpu.device, &gpu.queue, &mut rt.images);
        renderer.prepare_surfaces(&gpu.device, &gpu.queue, &rt.surfaces, px);
        renderer.prepare(
            &gpu.device,
            &gpu.queue,
            &mut rt.text.atlas,
            &rt.instances,
            px,
        );
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        renderer.draw(&mut encoder, &target.view, rt.clear_color());
        target.copy(&mut encoder);
        renderer.submit(&gpu.queue, encoder);
        target.read(&gpu.device)
    };
    let pixel = |rgba: &[u8], x: u32, y: u32| -> [u8; 4] {
        let i = ((y * 1440 + x) * 4) as usize;
        [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
    };

    // 1. Gallery card corners must clip to the card's 10pt radius (never paint red outside corner).
    let gal = render(&mut rt, &mut renderer, 0.0);
    let card = rt.presented("record-card-0").unwrap().0;
    let c_tl = pixel(&gal, card[0].round() as u32, card[1].round() as u32);
    let c_tr = pixel(
        &gal,
        (card[0] + card[2] - 1.).round() as u32,
        card[1].round() as u32,
    );
    let c_in = pixel(
        &gal,
        (card[0] + 40.).round() as u32,
        (card[1] + 40.).round() as u32,
    );
    assert!(
        c_in[0] > 180 && c_in[1] < 80,
        "expected red inside cover: {c_in:?}"
    );
    assert!(
        c_tl[0] > 230 && c_tl[1] > 230 && c_tl[2] > 230,
        "gallery card TL overflowed: {c_tl:?}"
    );
    assert!(
        c_tr[0] > 230 && c_tr[1] > 230 && c_tr[2] > 230,
        "gallery card TR overflowed: {c_tr:?}"
    );

    // 2. Center Peek modal corners must clip cover banner to 8pt radius (no square red corner bleed).
    rt.state.open_record(0);
    rt.state.record_peek.as_mut().unwrap().mode = crate::state::PeekMode::Center;
    let peek = render(&mut rt, &mut renderer, 2.0);
    let modal = rt.presented("record-peek-center").unwrap().0;
    let p_tl = pixel(&peek, modal[0].round() as u32, modal[1].round() as u32);
    let p_tr = pixel(
        &peek,
        (modal[0] + modal[2] - 1.).round() as u32,
        modal[1].round() as u32,
    );
    let p_in = pixel(
        &peek,
        (modal[0] + 40.).round() as u32,
        (modal[1] + 40.).round() as u32,
    );
    assert!(
        p_in[0] > 180 && p_in[1] < 80,
        "expected red inside center peek cover: {p_in:?}"
    );
    assert!(
        !(p_tl[0] > 180 && p_tl[1] < 80),
        "center peek cover overflowed TL rounded corner: {p_tl:?}"
    );
    assert!(
        !(p_tr[0] > 180 && p_tr[1] < 80),
        "center peek cover overflowed TR rounded corner: {p_tr:?}"
    );

    // 3. Cover editor UI switches fit to Contain and updates focal point + Gallery card rendering.
    let peek_page = rt.state.record_peek.as_ref().unwrap().page.clone();
    rt.state.open_page_cover(
        &peek_page,
        &format!("page-cover-open-{}-peek", peek_page.id),
    );
    rt.invalidate();
    rt.frame(4.0);
    click(&mut rt, "cover-fit-contain");
    assert_eq!(
        rt.state.record_peek.as_ref().unwrap().page.cover,
        Some(moss_core::PageCover::Image {
            asset: asset.clone(),
            position: 0.5,
            position_x: 0.5,
            fit: moss_core::CoverFit::Contain,
        })
    );
    click(&mut rt, "cover-reposition");
    click(&mut rt, "cover-focal-0-1");
    click(&mut rt, "cover-position-save");
    assert_eq!(
        rt.state.record_peek.as_ref().unwrap().page.cover,
        Some(moss_core::PageCover::Image {
            asset: asset.clone(),
            position: 0.5,
            position_x: 0.0,
            fit: moss_core::CoverFit::Contain,
        })
    );
    assert!(rt.state.finish_page_cover());
    assert!(rt.state.close_peek());

    // In Contain mode with position_x = 0.0, the portrait image sits on the left and uses a
    // pure white (#FFFFFF) letterbox backdrop on the right in both light and dark themes.
    let gal_contain = render(&mut rt, &mut renderer, 6.0);
    let card = rt.presented("record-card-0").unwrap().0;
    let left_px = pixel(
        &gal_contain,
        (card[0] + 40.).round() as u32,
        (card[1] + 80.).round() as u32,
    );
    let right_px = pixel(
        &gal_contain,
        (card[0] + card[2] - 40.).round() as u32,
        (card[1] + 80.).round() as u32,
    );
    assert!(
        left_px[0] > 180 && left_px[1] < 80,
        "expected red image on left in contain(x=0): {left_px:?}"
    );
    assert_eq!(
        right_px,
        [255, 255, 255, 255],
        "expected pure white letterbox backdrop in light mode"
    );

    // 4. Gallery Layout Image fit controls ALL cards in that Gallery view (even in dark mode,
    //    with a pure white backdrop for Contain), while individual record pages keep their own fit.
    rt.state.prefs.dark = Some(true);
    let db_id = rt
        .state
        .tab()
        .unwrap()
        .database
        .as_ref()
        .unwrap()
        .id
        .clone();
    let second = rt
        .state
        .store
        .create_record(&db_id, "Second Portrait", &Default::default())
        .unwrap();
    let second_page = rt.state.store.ensure_record_page(&second.id).unwrap();
    rt.state
        .store
        .set_page_cover_if_unchanged(
            &ws,
            &second_page.id,
            &None,
            Some(moss_core::PageCover::image(asset.clone(), 0.5)),
        )
        .unwrap();
    rt.state.query_records();
    open_gallery_layout(&mut rt);
    click(&mut rt, "gallery-fit-contain");
    rt.state.view_management = None;
    assert_eq!(
        rt.state.tab().unwrap().database.as_ref().unwrap().views[4].config["gallery_fit"],
        "contain"
    );
    let gal_dark_contain = render(&mut rt, &mut renderer, 8.0);
    let second_idx = rt
        .state
        .tab()
        .unwrap()
        .records
        .iter()
        .position(|r| r.id == second.id)
        .unwrap();
    let card2 = rt
        .presented(&format!("record-card-{second_idx}"))
        .unwrap()
        .0;
    let c2_edge = pixel(
        &gal_dark_contain,
        (card2[0] + 15.).round() as u32,
        (card2[1] + 80.).round() as u32,
    );
    let c2_mid = pixel(
        &gal_dark_contain,
        (card2[0] + card2[2] * 0.5).round() as u32,
        (card2[1] + 80.).round() as u32,
    );
    assert_eq!(
        c2_edge,
        [255, 255, 255, 255],
        "expected white Contain backdrop in dark mode on gallery-fit=contain"
    );
    assert!(
        c2_mid[0] > 180 && c2_mid[1] < 80,
        "expected red portrait centered on card 2: {c2_mid:?}"
    );
    // Record page itself still has its own Cover fit (not mutated by Gallery Layout).
    let stored_second = rt.state.store.get_page(&second_page.id).unwrap().unwrap();
    assert_eq!(
        stored_second.cover,
        Some(moss_core::PageCover::image(asset.clone(), 0.5))
    );

    // Switching Gallery Layout back to Cover restores full-bleed cropping across all cards.
    open_gallery_layout(&mut rt);
    click(&mut rt, "gallery-fit-cover");
    rt.state.view_management = None;
    let gal_dark_cover = render(&mut rt, &mut renderer, 10.0);
    let card0 = rt.presented("record-card-0").unwrap().0;
    let c0_right = pixel(
        &gal_dark_cover,
        (card0[0] + card0[2] - 40.).round() as u32,
        (card0[1] + 80.).round() as u32,
    );
    assert!(
        c0_right[0] > 180 && c0_right[1] < 80,
        "expected Gallery Cover fit to override card 0 to full bleed: {c0_right:?}"
    );

    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn gallery_default_prefers_covers_over_text_and_loads_covers_across_pages() {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    let (mut rt, path) = database_runtime(4);
    rt.state.page_cover.set_waker(Arc::new(|| {}));
    rt.poll = Some(crate::poll);
    let ws = rt.state.workspace.id.clone();
    let db_id = rt
        .state
        .tab()
        .unwrap()
        .database
        .as_ref()
        .unwrap()
        .id
        .clone();

    let make_png = |r: u8, g: u8, b: u8| -> Vec<u8> {
        let p = path.join(format!("c-{r}-{g}-{b}.png"));
        rune::render::write_png(&p, 8, 8, &[r, g, b, 255].repeat(64)).unwrap();
        std::fs::read(&p).unwrap()
    };

    // Create 14 records so load_limit=10 splits across Page 1 (10 cards) and Page 2 (4 cards).
    // Record 0 has BOTH first-block heading text AND an image cover.
    // Record 1 has first-block text and NO cover.
    // Records 2..14 have heading text AND distinct image covers.
    let mut record_assets = Vec::new();
    for i in 0..14u8 {
        let rec = rt
            .state
            .store
            .create_record(&db_id, &format!("Item {i:02}"), &Default::default())
            .unwrap();
        let page = rt.state.store.ensure_record_page(&rec.id).unwrap();
        rt.state
            .store
            .save_blocks(
                &page.id,
                &[moss_core::Block {
                    id: moss_core::new_id(),
                    page_id: page.id.clone(),
                    kind: moss_core::BlockKind::Heading1,
                    text: format!("Notes for item {i:02}"),
                    checked: false,
                    depth: 0,
                    sort_order: 0,
                    config: serde_json::json!({}),
                }],
            )
            .unwrap();
        if i != 1 {
            let asset = rt
                .state
                .store
                .import_cover_image(&make_png(i.wrapping_mul(17).wrapping_add(20), 90, 180))
                .unwrap();
            rt.state
                .store
                .set_page_cover_if_unchanged(
                    &ws,
                    &page.id,
                    &None,
                    Some(moss_core::PageCover::image(asset.clone(), 0.5)),
                )
                .unwrap();
            record_assets.push((rec.id, page.id, Some(asset)));
        } else {
            record_assets.push((rec.id, page.id, None));
        }
    }

    // Set load_limit=10 while keeping gallery_preview UNSET (default `{}`).
    let view_id = rt.state.tab().unwrap().database.as_ref().unwrap().views[4]
        .id
        .clone();
    let db = rt
        .state
        .store
        .edit_view_config(&db_id, &view_id, moss_core::ViewKind::Gallery, |cfg| {
            *cfg = serde_json::json!({ "load_limit": 10 });
            Ok(())
        })
        .unwrap();
    crate::ui::property_visibility::sync_database(&mut rt.state, &db);
    rt.state.move_record_page(0);

    let wait_for_all_covered = |rt: &mut Runtime<State>| -> (Vec<usize>, Vec<usize>) {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            rt.invalidate();
            rt.frame(1. / 60.);
            let tab = rt.state.tab().unwrap();
            let covered: Vec<usize> = tab
                .records
                .iter()
                .enumerate()
                .filter(|(_, r)| tab.gallery_covers.contains_key(&r.id))
                .map(|(i, _)| i)
                .collect();
            let uncovered: Vec<usize> = tab
                .records
                .iter()
                .enumerate()
                .filter(|(_, r)| !tab.gallery_covers.contains_key(&r.id))
                .map(|(i, _)| i)
                .collect();
            if covered
                .iter()
                .all(|&idx| rt.find(&format!("gallery-cover-image-{idx}")).is_some())
            {
                return (covered, uncovered);
            }
            assert!(
                Instant::now() < deadline,
                "expected gallery cover images {:?} did not appear; loaded={}, errors={:?}",
                covered,
                rt.state.page_cover.images.len(),
                rt.state.page_cover.image_errors
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    };

    // 1. Default unset gallery_preview: every covered record on Page 1 shows its cover
    //    even though every record has a non-empty Heading1 block, while any uncovered
    //    record shows no cover image (falls back to text preview).
    let (p1_covered, p1_uncovered) = wait_for_all_covered(&mut rt);
    assert!(
        p1_covered.len() >= 9,
        "expected >=9 covered cards on page 1: {p1_covered:?}"
    );
    for idx in &p1_uncovered {
        assert!(rt.find(&format!("gallery-cover-image-{idx}")).is_none());
    }

    // 2. Explicit Page content mode switches covered records with text back to text previews.
    open_gallery_layout(&mut rt);
    click(&mut rt, "gallery-preview-page_content");
    rt.invalidate();
    rt.frame(1. / 60.);
    for idx in &p1_covered {
        assert!(rt.find(&format!("gallery-cover-image-{idx}")).is_none());
    }

    // 3. Explicit Page cover mode switches back to showing covers.
    click(&mut rt, "gallery-preview-page_cover");
    let (p1_covered_after, _) = wait_for_all_covered(&mut rt);
    assert_eq!(p1_covered_after, p1_covered);

    // 4. Paginate to Page 2 (records 10..14 reuse slot indices 0..4): every cover must load
    //    even though gallery-preview-{0..3} rects did not move.
    rt.state.view_management = None;
    rt.state.move_record_page(10);
    let (p2_covered, _) = wait_for_all_covered(&mut rt);
    assert!(
        p2_covered.len() >= 3,
        "expected >=3 covered cards on page 2: {p2_covered:?}"
    );

    // 5. Replacing a Page 2 record's cover image in place loads and renders the new asset.
    let target_idx = p2_covered[0];
    let target_rec_id = rt.state.tab().unwrap().records[target_idx].id.clone();
    let (_, page_id, old_asset) = record_assets
        .iter()
        .find(|(id, _, _)| id == &target_rec_id)
        .unwrap();
    let replacement = rt
        .state
        .store
        .import_cover_image(&make_png(240, 200, 30))
        .unwrap();
    rt.state
        .store
        .set_page_cover_if_unchanged(
            &ws,
            page_id,
            &old_asset
                .as_ref()
                .map(|a| moss_core::PageCover::image(a.clone(), 0.5)),
            Some(moss_core::PageCover::image(replacement.clone(), 0.5)),
        )
        .unwrap();
    rt.state.query_records();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !rt.state.page_cover.images.contains_key(&replacement) {
        rt.invalidate();
        rt.frame(1. / 60.);
        assert!(Instant::now() < deadline, "replacement cover did not load");
        std::thread::sleep(Duration::from_millis(2));
    }
    rt.invalidate();
    rt.frame(1. / 60.);
    assert!(
        rt.find(&format!("gallery-cover-image-{target_idx}"))
            .is_some()
    );

    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}
