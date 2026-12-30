// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod gi_ultra;
mod legacy;
mod loader_lock;

use std::path::Path;
use std::sync::PoisonError;

use anyhow::{Context, Result};
use coroq_hle::diag::exit_origin::{self, Event};
use coroq_hle::modules::input::gameinput::truekeys;
use coroq_loader::LoadedImage;

use crate::{Console, Unimplemented};
use loader_lock::LoaderLock;

const IMAGES: &str = "images";

fn beside<T: Send + 'static>(name: &str, work: impl Fn() -> T + Clone + Send + 'static) -> impl FnOnce() -> T {
    let thread = std::thread::Builder::new().name(name.to_owned()).spawn(work.clone());
    move || match thread {
        Ok(thread) => thread.join().unwrap_or_else(|payload| std::panic::resume_unwind(payload)),
        Err(_) => work(),
    }
}

fn stored_title(exe: &Path, cfg: &coroq_base::Config) -> Result<coroq_loader::StoredImage> {
    let original = std::fs::read(exe).with_context(|| format!("reading {}", exe.display()))?;
    let mut prepared = coroq_loader::prepare(&original)?;
    drop(original);
    if prepared.original_hash.to_hex().as_str() == gi_ultra::BUILD {
        let start = prepared.info.rva_to_file_offset(gi_ultra::TABLE);
        let end = prepared.info.rva_to_file_offset(gi_ultra::TABLE + gi_ultra::SIZE as u32 - 1);
        let table = start.zip(end).and_then(|(lo, hi)| prepared.bytes.get_mut(lo as usize..=hi as usize));
        if table.is_some_and(gi_ultra::repair) {
            tracing::info!("reflections: finite Ultra GI reflection ranges in the prepared image");
        } else {
            tracing::warn!("reflections: the GI range table is not the expected one, its ranges left as they are");
        }
    }
    coroq_loader::store(prepared, &cfg.cache_subdir(IMAGES)?)
}

pub fn run(
    exe: &Path,
    unimplemented: Unimplemented,
    strict: bool,
    execute: bool,
    console: Option<Console>,
    stream_budget: Option<u64>,
    card_budget: Option<u64>,
    title_args: &[String],
) -> Result<()> {
    coroq_hle::memory::ballast::refuse_gone().map_err(anyhow::Error::msg)?;
    use std::sync::Arc;
    use coroq_hle::{HleResolver, HostPolicy};
    use coroq_loader::{BindReport, UnimplementedPolicy, WithTitleDlls};

    let cfg = coroq_base::Config::load()?;
    redact_title(exe, cfg.game_dir.as_deref(), None);
    tracing::info!(
        "game save: COROQ_SAVE_FAILURE_DIAG={}",
        u8::from(coroq_hle::modules::storage::xgamesave::failure_diagnostics())
    );
    if let Some(console) = console {
        coroq_loader::report::set_console(matches!(console, Console::SeriesS));
    }
    coroq_hle::modules::system::lifecycle::wait_for_previous();
    if execute {
        coroq_hle::modules::system::xmem::hold_low_memory_before_device();
    }
    let title = {
        let (exe, cfg) = (exe.to_owned(), cfg.clone());
        beside("title image", move || stored_title(&exe, &cfg))
    };
    if execute {
        crate::mfg_unlocker::before_device();
        if !coroq_hle::mfg_unlocker::loaded() {
            coroq_hle::modules::input::gameinput::open_pads_ahead();
        }
        coroq_hle::settings::try_other_screen();
        crate::preflight::check(crate::preflight::For::Run);
        coroq_hle::tape::start();
    }
    for (name, reason) in [
        ("COROQ_DESKTOP_LOG", "the desktop launcher owns the log window"),
        ("COROQ_LAUNCHER_UI", "the desktop launcher owns the interface"),
    ] {
        if std::env::var_os(name).is_some() {
            tracing::info!("launcher: {name} ignored by the engine ({reason})");
        }
    }
    if let Ok(said) = std::env::var("COROQ_CHECK_SAID") {
        tracing::info!(
            said,
            "launcher: the check of the prepared shaders before this start, in milliseconds (kept: nothing the last \
             check read has changed, its answer stands; read: read again; made: pipelines made first; passed: some \
             made, the player passed over the others)"
        );
    }
    if execute {
        coroq_hle::modules::system::lifecycle::start_window(exe)?;
    }
    let stored = title()?;
    let original_hash = stored.original_hash;
    let hash = original_hash.to_hex();
    match coroq_game::identify_build(&hash) {
        Some(build) => println!("build          {} ({hash})", build.label),
        None => println!("build          unknown ({hash})"),
    }
    let images = cfg.cache_subdir(IMAGES)?;
    coroq_hle::modules::graphics::d3d12x::use_shader_cache(cfg.store_subdir(coroq_base::store::TRANSLATIONS)?);
    let replacements = beside("shader replacements", coroq_hle::modules::graphics::d3d12x::shader_replace::open);
    coroq_hle::textures::mips::init_stream_diagnostics();
    coroq_hle::modules::storage::dstorage::use_cache(cfg.cache_subdir("dstorage")?);
    let image = coroq_loader::load(stored)?;
    replacements().map_err(anyhow::Error::msg)?;
    if let Some(heartbeat) = coroq_loader::watchdog_heartbeat(image.base(), &original_hash) {
        coroq_hle::modules::graphics::d3d12x::feed_watchdog_at(heartbeat);
    }
    coroq_hle::runtime::set_main_image(image.base());
    coroq_hle::runtime::set_image_path(image.base(), exe);
    coroq_hle::modules::system::kernel::set_title_args(exe, title_args);
    println!(
        "mapped at      {:#x} (preferred {:#x})",
        image.base(),
        image.info().image_base
    );
    let resolver = HleResolver::new(if strict {
        HostPolicy::none()
    } else {
        HostPolicy::default()
    });
    let wanted = |dll: &str| title_dll(&resolver.host, dll);
    let title_dir = exe.parent().unwrap_or(Path::new("."));
    let package_dir = cfg.game_dir.as_deref().unwrap_or(title_dir);
    let (manifest_path, manifest) = read_manifest(package_dir);
    redact_title(exe, cfg.game_dir.as_deref(), Some(&manifest));
    let title = coroq_hle::runtime::Title::from_manifest(&manifest).or_own(&manifest_path, !manifest.is_empty());
    if title.id != 0 {
        preserve_zero_title_data(&cfg.data_dir, title.id);
    }
    let storage = cfg.data_subdir(&format!("{:08X}/storage", title.id))?;
    println!(
        "title          {:08X}, storage {} ({} MB)",
        title.id,
        storage.display(),
        title.storage_bytes >> 20
    );
    coroq_hle::modules::storage::files::mount_at('G', package_dir);
    let temp = cfg.data_subdir(&format!("{:08X}/temp", title.id))?;
    coroq_hle::modules::storage::files::mount_at('T', &temp);
    coroq_hle::runtime::set_title(coroq_hle::runtime::Title { storage, ..title });
    coroq_hle::settings::select_console(console.map(|console| match console {
        Console::SeriesX => coroq_hle::device::console::Console::SeriesX,
        Console::SeriesS => coroq_hle::device::console::Console::SeriesS,
    }));
    println!("console        {}", coroq_hle::device::console::current().name());
    coroq_loader::report::set_console(matches!(
        coroq_hle::device::console::current(),
        coroq_hle::device::console::Console::SeriesS
    ));
    let pipelines = match coroq_hle::device::console::current() {
        coroq_hle::device::console::Console::SeriesS => Console::SeriesS,
        _ => Console::SeriesX,
    };
    let pipelines = cfg.cache_subdir(pipelines.pipeline_subdir())?;
    if let Some(shared) = cfg.shared_dir() {
        coroq_base::ensure_outside_repo(&shared)?;
        crate::shared_store::migrate(&cfg.cache_dir, &pipelines, &shared, false);
        coroq_hle::modules::graphics::d3d12x::use_shared_store(shared);
    }
    coroq_hle::modules::graphics::d3d12x::use_pipeline_cache(pipelines);
    crate::precompile::manifest_for_play(match coroq_hle::device::console::current() {
        coroq_hle::device::console::Console::SeriesS => Console::SeriesS,
        _ => Console::SeriesX,
    });
    coroq_hle::memory::card_budget::ask(card_budget.map(|mb| mb << 20));
    truekeys::start(title_dir);
    let file_of = |name: &str| truekeys::file_in(title_dir, name);
    let dlls = coroq_loader::load_title_dlls(image.info(), &file_of, &images, &wanted)?;
    for (name, dll) in &dlls {
        println!("title dll      {name} at {:#x}", dll.base());
        coroq_hle::runtime::set_image_path(dll.base(), &title_dir.join(name));
        truekeys::mapped(name, dll);
    }

    let policy = match unimplemented {
        Unimplemented::Trap => UnimplementedPolicy::Trap,
        Unimplemented::Zero => UnimplementedPolicy::ReturnZero,
    };
    let with_dlls = WithTitleDlls {
        inner: &resolver,
        dlls: &dlls,
    };
    let show = |name: &str, report: BindReport| {
        println!(
            "bound          {name}: {} hle, {} host, {} title, {} missing",
            report.hle,
            report.host,
            report.title,
            report.missing.len()
        );
        for m in &report.missing {
            println!("  missing      {}!{}", m.dll, m.symbol);
            coroq_hle::platform::note_missing_import(&m.dll, &m.symbol);
        }
    };
    for (name, dll) in &dlls {
        show(name, dll.bind_imports(&with_dlls, policy)?);
    }
    let exe_name = exe.file_name().unwrap_or_default().to_string_lossy();
    show(&exe_name, image.bind_imports(&with_dlls, policy)?);
    for title in dlls.iter().map(|(_, dll)| dll).chain([&image]) {
        coroq_hle::memory::census::title_image(title.base());
        coroq_hle::tape::title_image(title.base(), title.info().size_of_image as usize);
    }
    if !execute {
        println!("not executing (pass --execute to start the title)");
        return Ok(());
    }
    coroq_hle::modules::system::xmem::hold_low_memory();
    coroq_hle::settings::read_start_settings();
    coroq_hle::modules::system::placement::start();
    coroq_hle::platform::thread_policy::init();
    let settings = coroq_hle::runtime::title().settings_file();
    coroq_hle::tape::attach("settings.ini", &settings);
    coroq_hle::tape::attach("graphics.json", coroq_hle::settings::graphics_file());
    coroq_hle::settings::load(settings);
    coroq_loader::log_crashes_to(temp.with_file_name("crashes.log"));
    coroq_hle::nr::begin_run(temp.with_file_name("nr-session.lock"), env!("CARGO_PKG_VERSION"));
    coroq_loader::report_crashes();
    coroq_loader::stale_job_guard(&hash, image.base());
    coroq_loader::report::at_crash(|| {
        coroq_hle::modules::input::gameinput::release_pads();
        coroq_hle::modules::storage::xgamesave::drain_on_exit("the crash report's end");
    });
    coroq_hle::modules::system::kernel::report_host_aborts();
    coroq_hle::modules::graphics::d3d12x::report_failures();
    coroq_hle::modules::graphics::d3d12x::frame_file();
    coroq_hle::runtime::use_console_timers();
    coroq_hle::runtime::report_power_mode();
    coroq_hle::modules::graphics::d3d12x::stacks_at_stall(coroq_loader::stacks_report);
    coroq_hle::modules::graphics::d3d12x::stack_of_one(coroq_loader::stack_of, coroq_loader::stacks_of);
    coroq_loader::start_cpu_sampler();
    #[cfg(feature = "diagnostics")]
    diagnostics();
    dlss_ahead(&hash, &cfg.cache_dir);
    crate::hooks::scene_queue::install(&hash, image.base());
    crate::hooks::packet_list::install(&hash, image.base());
    crate::hooks::subrender::recording_threads(&hash, image.base());
    crate::hooks::subrender::room_in_phase_queue(&hash, image.base());
    bvh_builder(&image, &hash)?;
    crate::hooks::constant_uploads(&hash, image.base());
    crate::hooks::frame_constants::install(&hash, image.base());
    crate::hooks::capacities(&hash, image.base());
    let wide = crate::hooks::screen::screen_output(&hash, image.base());
    if !wide {
        crate::hooks::screen::native_output(&hash, image.base());
    }
    crate::hooks::pieces::install(&hash, image.base()).map_err(anyhow::Error::msg)?;
    crate::hooks::stream_pager(&hash, image.base(), stream_budget.map(|mb| mb << 20)).map_err(anyhow::Error::msg)?;
    crate::hooks::mips::install(&hash, image.base()).map_err(anyhow::Error::msg)?;
    crate::hooks::streamed_final(&hash, image.base());
    crate::hooks::render_phases(&hash, image.base());
    crate::hooks::render_phases_create(&hash, image.base());
    crate::hooks::reflex(&hash, image.base());
    crate::hooks::job_waits::install(&hash, image.base());
    crate::hooks::spare_threads::install(&hash, image.base());
    unsafe { crate::hooks::water_order::install(&hash, image.base(), image.info().size_of_image as usize) };
    crate::hooks::spin_fixes::install(&hash, image.base());
    crate::hooks::job_queue::install(&hash, image.base());
    crate::hooks::followers::install(&hash, image.base());
    crate::hooks::asset_pass::install(&hash, image.base());
    crate::hooks::content_reload::install(&hash, image.base());
    crate::hooks::missing_parts::install(&hash, image.base());
    crate::hooks::marked_last::install(&hash, image.base());
    crate::hooks::bone_numbers::install(&hash, image.base());
    crate::hooks::last_collection::install(&hash, image.base());
    crate::hooks::loading_draw::install(&hash, image.base());
    crate::hooks::far_lights::install(&hash, image.base());
    crate::hooks::small_constants::install(&hash, image.base());
    crate::hooks::fence_wait::install(&hash, image.base());
    crate::hooks::global_tables(&hash, image.base());
    crate::hooks::descriptor_tables(&hash, image.base());
    crate::hooks::wcheap_final(&hash, image.base());
    dlss(&hash, &image)?;
    if coroq_hle::dlss::guard_native_resets()
        && let Some(mode) = coroq_game::hooks::find_build_hooks(&hash).and_then(|h| h.upscaler_mode)
    {
        crate::hooks::renderer_reset(image.base(), &mode, false);
    }
    crate::hooks::teleport_source(&hash, image.base());
    coroq_hle::dlss::report_start();
    crate::hooks::view_pool_free(&hash, image.base());
    crate::hooks::stream_band_choice(&hash, image.base());
    crate::hooks::settings(&hash, image.base());
    crate::hooks::title_levels::install(&hash, image.base());
    crate::hooks::reflections::install(&hash, image.base());
    crate::hooks::world_light::install(&hash, image.base());
    crate::hooks::sun_shadows::install(&hash, image.base());
    crate::hooks::bench_clock::install(&hash, image.base());
    crate::hooks::shadow_programs::install(&hash, image.base());
    crate::hooks::console_pace::install(&hash, image.base());
    crate::hooks::light_count::install(&hash, image.base());
    crate::hooks::shadow_census::install(&hash, image.base());
    crate::hooks::still_lamps::install(&hash, image.base());
    crate::hooks::object_distances::install(&hash, image.base());
    crate::hooks::ray_scene::install(&hash, image.base());
    crate::hooks::many_doors::install(&hash, image.base());
    crate::hooks::view_margin::install(&hash, image.base());
    crate::hooks::moving_lamps::install(&hash, image.base());
    crate::hooks::next_body::install(&hash, image.base());
    crate::hooks::next_cloth::install(&hash, image.base());
    crate::hooks::small_objects::install(&hash, image.base());
    crate::hooks::stream_pace::install(&hash, image.base());
    crate::hooks::save_wait::install(&hash, image.base());
    crate::hooks::world_loader::install(&hash, image.base());
    if crate::hooks::first_person::install(&hash, image.base()) {
        coroq_hle::first_person::set_hooked();
    }
    if crate::hooks::screen_fx::install(&hash, image.base()) {
        coroq_hle::screen_fx::set_hooked();
    }
    if crate::hooks::camera_fov::install(&hash, image.base()) {
        coroq_hle::camera_fov::set_hooked();
    }
    crate::hooks::exposure::install(&hash, &image);
    crate::hooks::density::install(&hash, image.base());
    crate::hooks::population_watch::install(&hash, image.base());
    crate::hooks::model_check::install(&hash, image.base());
    crate::hooks::mixer_lock::install(&hash, image.base());
    crate::hooks::step_lock::install(&hash, image.base());
    crate::hooks::sound_orders::install(&hash, image.base());
    crate::hooks::sound_effects::install(&hash, image.base());
    crate::hooks::audio_start::install(&hash, image.base());
    crate::hooks::water_glass::install(&hash, image.base());
    crate::hooks::near_detail::install(&hash, image.base());
    crate::hooks::phone_exposure::install(&hash, image.base());
    crate::hooks::hdr_highlights::install(&hash, image.base());
    crate::hooks::rain_height_range(&hash, image.base());
    crate::hooks::instance_list::install(&hash, image.base(), image.info().size_of_image as usize);
    crate::hooks::weather::install(&hash, image.base());
    crate::hooks::rain::install(
        &hash,
        image.base(),
        image.info().size_of_image as usize,
        crate::hooks::weather::installed(),
    );
    crate::hooks::weather::sky_clock(&hash, image.base());
    crate::hooks::indoors::install(&hash, image.base());
    crate::hooks::looks_watch::install(&hash, image.base());
    crate::hooks::copy_back::install(&hash, image.base()).map_err(anyhow::Error::msg)?;
    #[cfg(feature = "diagnostics")]
    crate::hooks::mip_counts(&hash, image.base());
    #[cfg(feature = "diagnostics")]
    crate::hooks::speech(&hash, image.base());
    crate::hooks::video_planes(&hash, image.base());
    crate::hooks::heap_events::heap_events(&hash, image.base());
    crate::hooks::view_entry::install(&hash, image.base());
    crate::hooks::pool_walk::install(&hash, image.base());
    crate::hooks::target_layout::install(&hash, image.base());
    crate::hooks::title_release::install(&hash, image.base());
    coroq_hle::modules::input::gameinput::mouse::install(&hash, image.base());
    crate::hooks::map_stage::install(&hash, image.base());
    let wide = wide && !coroq_hle::display::interface_centred();
    crate::hooks::wide_ui::install(&hash, image.base(), wide);
    crate::hooks::title_cards::install(&hash, image.base(), wide);
    crate::hooks::opening_movies::install(&hash, image.base());
    coroq_hle::modules::input::gameinput::pad_effects::install(&hash, image.base());
    coroq_hle::modules::input::gameinput::pad_feel::install(&hash, image.base());
    coroq_hle::modules::input::gameinput::stars::install(&hash, image.base());
    coroq_hle::modules::input::gameinput::speaker::install(&hash, image.base());
    if truekeys::in_charge() {
        const MESSAGES: &str = "ext-ms-win-rtcore-ntuser-message-ansi";
        let dispatch = coroq_hle::modules::system::lifecycle::DispatchMessageA as *const () as usize;
        if image.hook_import(MESSAGES, "DispatchMessageA", dispatch)?.is_none() {
            tracing::warn!("truekeys: no call for the window's messages here: it takes the wheel over our screens too");
        }
    } else {
        use coroq_hle::modules::input::gameinput::prompts;
        let by_place = (prompts::placed_keys as fn() -> _, prompts::place as fn() -> _);
        crate::hooks::prompts::install(&hash, image.base(), prompts::pictures, prompts::keycaps, by_place, prompts::glyphs);
    }
    coroq_hle::modules::input::gameinput::driving::install(&hash, image.base());
    crate::hooks::job_pool::install(&hash, image.base());
    crate::hooks::worker_pools::install(&hash, image.base());
    crate::hooks::asset_requests::install(&hash, image.base());
    crate::hooks::record_pools::install(&hash, image.base());
    crate::hooks::trees::install(&hash, image.base());
    crate::hooks::tree_detail::install(&hash, image.base());
    crate::hooks::cutscene_bars::install(&hash, image.base());
    crate::hooks::pool_full::install(&hash, image.base());
    crate::hooks::model_info::install(&hash, image.base());
    {
        let known = coroq_game::hooks::find_build_hooks(&hash).is_some();
        let size = image.info().size_of_image as usize;
        unsafe {
            coroq_hle::guards::child::install(&hash, image.base());
            coroq_hle::guards::record_set::install(image.base(), size, known);
        }
    }
    crate::title_opt::install(&hash, image.base(), image.info());
    let late = LateDlls {
        host: resolver.host.clone(),
        title_dir: title_dir.to_owned(),
        cache_dir: images,
        policy,
        mapped: std::sync::Mutex::new(dlls.clone()),
        lock: LoaderLock::default(),
    };
    coroq_hle::runtime::set_title_dll_loader(Box::new(move |file| {
        late.load(file, show).map_err(|e| format!("{e:#}"))
    }));
    let scripts = crate::mods::load();
    let hooks = crate::host_dlls::load(&image, exe);
    crate::mods::load_scripts(&scripts, &hooks);
    crate::hooks::bench_menu::install(&hash, image.base());
    coroq_hle::modules::system::lifecycle::loading();
    crate::crash_test::arm();
    let main = unsafe { Arc::new(image).spawn_main(dlls, title_thread)? };
    let code = main
        .join()
        .map_err(|_| anyhow::anyhow!("title main thread panicked"))??;
    exit_origin::record(Event::TitleReturn(code));
    coroq_hle::nr::clean_exit(code);
    coroq_hle::modules::graphics::d3d12x::save_pipeline_cache();
    coroq_hle::modules::system::lifecycle::shutdown::wait_if_requested();
    println!("title exited with {code}");
    if execute && coroq_hle::modules::system::lifecycle::shutdown::clean() {
        coroq_hle::modules::system::lifecycle::exit_clean(coroq_hle::modules::system::lifecycle::Quit::Title(code));
    }
    Ok(())
}

fn title_thread() {
    use coroq_hle::platform::processors::power;

    exit_origin::record(Event::ThreadStarted);
    coroq_hle::modules::system::placement::title_thread();
    power::record(power::Phase::Execution);
}

fn bvh_builder(image: &coroq_loader::LoadedImage, hash: &str) -> Result<()> {
    use coroq_hle::bvh;
    const DLL: &str = "xboxbvhbuilder";
    const PREBUILD: &str = "?GetRaytracingAccelerationStructurePrebuildInfo@XboxBvhBuilder@@";
    let imports = [
        (PREBUILD, bvh::prebuild as *const () as usize),
        ("?BuildRaytracingAccelerationStructureBatched2X@XboxBvhBuilder@@", bvh::build as *const () as usize),
        ("?RehydrateRaytracingAccelerationStructureBatched2X@XboxBvhBuilder@@", bvh::rehydrate as *const () as usize),
        ("?CopyRaytracingAccelerationStructure@XboxBvhBuilder@@", bvh::copy as *const () as usize),
    ];
    let bound = |symbol: &str| image.bound_import(DLL, symbol).is_some_and(|(_, at)| at != 0);
    if let Some((missing, _)) = imports.iter().find(|(symbol, _)| !bound(symbol)) {
        tracing::warn!("hook: none for the ray-tracing structure builder: no bound import {missing}");
        return Ok(());
    }
    if !crate::hooks::bvh_memory(hash, image.base()) {
        tracing::warn!("hook: none for the ray-tracing structure builder: its structure memory's functions are not detoured");
        return Ok(());
    }
    let mut console_prebuild = 0;
    for (symbol, entry) in imports {
        let original = image.hook_import(DLL, symbol, entry)?;
        if symbol == PREBUILD {
            console_prebuild = original.unwrap_or(0);
        }
        tracing::debug!("hook: {symbol} (host ray tracing)");
    }
    bvh::now_hooked(console_prebuild);
    coroq_hle::structures::before_the_title();
    Ok(())
}

fn dlss_ahead(hash: &str, cache_dir: &Path) {
    use coroq_hle::dlss::{self, start};
    let hooked = || coroq_game::hooks::find_build_hooks(hash).is_some_and(|h| h.upscaler_mode.is_some());
    if !start::on() || !dlss::wanted() || !hooked() {
        return;
    }
    crate::mfg_unlocker::load();
    if !crate::mfg_unlocker::lets_ngx_start_beside(start::beside_the_unlocker()) {
        return;
    }
    let needed_at_once = coroq_hle::dlssfg::requested() && dlss::own_asked();
    let unlocker = coroq_hle::mfg_unlocker::loaded().then(coroq_hle::mfg_unlocker::version);
    start::begin(cache_dir.join("ngx-starts.txt"), needed_at_once, unlocker);
}

fn upscaler_found(upscaler: u32, name: &str, found: &Result<String, String>) -> bool {
    match found {
        Ok(line) => println!("dlss           {name}: {line}"),
        Err(why) => {
            println!("dlss           {name} not there: {why}");
            coroq_hle::dlss::missing(upscaler, why);
        }
    }
    found.is_ok()
}

fn dlss(hash: &str, image: &coroq_loader::LoadedImage) -> Result<()> {
    use coroq_hle::dlss;
    let mode = coroq_game::hooks::find_build_hooks(hash).and_then(|h| h.upscaler_mode);
    if let Some(mode) = &mode {
        crate::hooks::own_upscaler_sizes(image.base(), mode);
    }
    let imports = [
        ("ffxCreateContext", dlss::create_context as *const () as usize),
        ("ffxDestroyContext", dlss::destroy_context as *const () as usize),
        ("ffxDispatch", dlss::dispatch as *const () as usize),
        ("ffxQuery", dlss::query as *const () as usize),
    ];
    if !dlss::wanted() {
        dlss::not_used("the native upscaler was requested at startup");
        return series_s_fallback(image, mode.as_ref(), &imports);
    }
    let not_used = |why: &str| {
        println!("dlss           not used: {why}");
        dlss::not_used(why);
    };
    let Some(mode) = mode else {
        not_used(&format!("{} (the upscaler's pick)", coroq_hle::refusal::NO_HOOKS));
        return Ok(());
    };
    if let Some((missing, _)) = imports.iter().find(|(symbol, _)| image.bound_import(FFX_DLL, symbol).is_none()) {
        not_used(&format!("{} {missing}", coroq_hle::refusal::NO_IMPORT));
        return Ok(());
    }
    crate::mfg_unlocker::load();
    let behind = dlss::start::behind();
    let mut ready = behind;
    if behind {
        println!("dlss           DLSS: NGX starts beside the title (COROQ_DLSS_START_AHEAD=0: waited for, as before)");
        dlss::start::then(|found| {
            upscaler_found(dlss::DLSS, "DLSS", found);
        });
    } else {
        let super_resolution = if dlss::start::begun() { dlss::start::settled() } else { dlss::prepare() };
        let super_resolution = match crate::mfg_unlocker::super_resolution_checked(&super_resolution) {
            Err(why) if super_resolution.is_ok() => Err(why),
            _ => super_resolution,
        };
        ready |= upscaler_found(dlss::DLSS, "DLSS", &super_resolution);
    }
    ready |= upscaler_found(dlss::FSR, "FSR", &coroq_hle::fsr::prepare());
    ready |= upscaler_found(dlss::XESS, "XeSS", &coroq_hle::xess::prepare());
    if !ready {
        not_used("neither DLSS, FSR nor XeSS is there");
        return series_s_fallback(image, Some(&mode), &imports);
    }
    if dlss::launcher_backend_missing() {
        not_used("the requested upscaler is unavailable");
        return series_s_fallback(image, Some(&mode), &imports);
    }
    take_upscaler_calls(image, &imports)?;
    if crate::hooks::upscaler_mode(image.base(), &mode) {
        crate::hooks::camera_source(hash, image.base());
        if behind {
            dlss::start::then(|_| generation_found());
        } else {
            generation_found();
        }
    }
    Ok(())
}

fn generation_found() {
    for line in coroq_hle::dlssfg::prepare() {
        println!("dlss           {line}");
    }
    let warp = coroq_hle::framewarp::prepare();
    println!("frame warp     {warp}");
    tracing::info!("{warp}");
}

const FFX_DLL: &str = "amd_fidelityfx_loader_xbox";

fn take_upscaler_calls(image: &coroq_loader::LoadedImage, imports: &[(&str, usize)]) -> Result<()> {
    for &(symbol, entry) in imports {
        image.hook_import(FFX_DLL, symbol, entry)?;
        tracing::debug!("hook: {symbol} (the upscaler's)");
    }
    Ok(())
}

fn series_s_fallback(
    image: &coroq_loader::LoadedImage,
    mode: Option<&coroq_game::hooks::UpscalerChoice>,
    imports: &[(&str, usize)],
) -> Result<()> {
    use coroq_hle::dlss::{self, SeriesSFallback};
    if !matches!(coroq_hle::device::console::current(), coroq_hle::device::console::Console::SeriesS) {
        return Ok(());
    }
    match dlss::series_s_fallback() {
        SeriesSFallback::Console => {
            println!("dlss           Series S fallback: none, the console's FidelityFX upscaler runs (COROQ_S_FALLBACK=console)");
        }
        SeriesSFallback::Taau => match mode {
            Some(mode) if crate::hooks::upscaler_fallback(image.base(), mode) => {
                println!("dlss           Series S fallback: the title's own temporal upscaler (COROQ_S_FALLBACK=taau)");
            }
            Some(_) => println!("dlss           Series S fallback: none, the title's upscaler pick is not detoured"),
            None => println!("dlss           Series S fallback: none, no hooks for this build (the upscaler's pick)"),
        },
        SeriesSFallback::Temporal | SeriesSFallback::Spatial => {
            if let Some((missing, _)) = imports.iter().find(|(symbol, _)| image.bound_import(FFX_DLL, symbol).is_none()) {
                println!("dlss           Series S fallback: none, no import {missing}");
                return Ok(());
            }
            dlss::answer_with_spatial();
            take_upscaler_calls(image, imports)?;
            println!("dlss           Series S fallback: NVIDIA Image Scaling, without anti-aliasing");
        }
    }
    Ok(())
}

#[cfg(feature = "diagnostics")]
fn diagnostics() {
    coroq_loader::dump_stacks_on_schedule();
    coroq_hle::modules::media::audio::timing_probe();
}

fn read_manifest(package_dir: &Path) -> (std::path::PathBuf, String) {
    let Some(path) = coroq_base::manifest::find_title_manifest(package_dir) else {
        return (package_dir.join(coroq_base::manifest::CONFIG), String::new());
    };
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            if coroq_base::manifest::is_fallback(&path) {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                println!("manifest       {name} (fallback)");
                tracing::info!("title manifest: {name} read in place of {}", coroq_base::manifest::CONFIG);
            }
            (path, text)
        }
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "title manifest: the file does not read");
            (path, String::new())
        }
    }
}

fn preserve_zero_title_data(data_root: &Path, title_id: u32) {
    if let Err(error) = legacy::preserve(data_root, title_id) {
        tracing::warn!("zero-id data: the copy from 00000000 to {title_id:08X} stopped: {error:#}");
    }
}

fn redact_title(exe: &Path, game_dir: Option<&Path>, manifest: Option<&str>) {
    use coroq_base::privacy::redact;
    for dir in [exe.parent(), game_dir].into_iter().flatten().filter(|d| !d.as_os_str().is_empty()) {
        redact(&dir.to_string_lossy(), "<game folder>", false);
        if let Ok(full) = std::path::absolute(dir) {
            redact(&full.to_string_lossy(), "<game folder>", false);
        }
    }
    if let Some(stem) = exe.file_stem() {
        redact(&stem.to_string_lossy(), "<title>", true);
    }
    for name in manifest.map(manifest_names).unwrap_or_default() {
        redact(&name, "<title>", true);
    }
}

fn manifest_names(manifest: &str) -> Vec<String> {
    let mut names = Vec::new();
    for (element, attribute) in [("<Identity", "Name"), ("<ShellVisuals", "DefaultDisplayName"), ("<Executable", "Name")] {
        let mut rest = manifest;
        while let Some(at) = rest.find(element) {
            let tag = &rest[at..];
            let end = tag.find('>').unwrap_or(tag.len());
            if let Some(value) = attribute_value(&tag[..end], attribute).filter(|v| !v.starts_with("ms-resource:")) {
                let value = value.strip_suffix(".exe").unwrap_or(value);
                names.push(value.to_owned());
                if element == "<Identity" {
                    names.extend(value.split('.').map(str::to_owned));
                }
            }
            rest = &tag[end..];
        }
    }
    names
}

fn attribute_value<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = tag;
    while let Some(at) = rest.find(name) {
        let after = &rest[at + name.len()..];
        let word = rest[..at].ends_with(char::is_whitespace);
        if word && let Some(value) = after.trim_start().strip_prefix('=') {
            let value = value.trim_start();
            let quote = value.chars().next().filter(|q| matches!(q, '"' | '\''))?;
            let value = &value[1..];
            return value.find(quote).map(|end| &value[..end]);
        }
        rest = after;
    }
    None
}

fn title_dll(host: &coroq_hle::HostPolicy, dll: &str) -> bool {
    !host.allows(dll) && !coroq_hle::registry().iter().any(|m| m.serves(dll))
}

struct LateDlls {
    host: coroq_hle::HostPolicy,
    title_dir: std::path::PathBuf,
    cache_dir: std::path::PathBuf,
    policy: coroq_loader::UnimplementedPolicy,
    mapped: std::sync::Mutex<Vec<(String, coroq_loader::LoadedImage)>>,
    lock: LoaderLock,
}

impl LateDlls {
    fn load(
        &self,
        file: &str,
        show: impl Fn(&str, coroq_loader::BindReport),
    ) -> Result<Option<usize>> {
        self.lock.hold(|| {
            if let Some(base) = coroq_hle::runtime::image_named(file) {
                return Ok(Some(base));
            }
            let fresh = self.map(file, &show)?;
            match attach_in_order(&fresh) {
                None => Ok(fresh.last().map(|(_, dll)| dll.base())),
                Some((refused, error)) => {
                    self.unmap(fresh, refused);
                    Err(error)
                }
            }
        })
    }

    fn map(
        &self,
        file: &str,
        show: &dyn Fn(&str, coroq_loader::BindReport),
    ) -> Result<Vec<(String, LoadedImage)>> {
        use coroq_hle::runtime::{image_named, set_image_path};
        use coroq_loader::WithTitleDlls;

        let mut mapped = self.mapped.lock().unwrap_or_else(PoisonError::into_inner);
        let wanted = |dll: &str| title_dll(&self.host, dll) && image_named(dll).is_none();
        let file_of = |name: &str| truekeys::file_in(&self.title_dir, name);
        let fresh = coroq_loader::load_title_dll(file, &file_of, &self.cache_dir, &wanted)?;
        let engine = coroq_hle::HleResolver::new(self.host.clone());
        let earlier = WithTitleDlls {
            inner: &engine,
            dlls: mapped.as_slice(),
        };
        let resolver = WithTitleDlls {
            inner: &earlier,
            dlls: &fresh,
        };
        for (name, dll) in &fresh {
            println!(
                "title dll      {name} at {:#x} (loaded by the title)",
                dll.base()
            );
            show(name, dll.bind_imports(&resolver, self.policy)?);
            set_image_path(dll.base(), &self.title_dir.join(name));
        }
        mapped.extend(fresh.iter().cloned());
        Ok(fresh)
    }

    fn unmap(&self, fresh: Vec<(String, LoadedImage)>, refused: usize) {
        let bases: Vec<usize> = fresh.iter().map(|(_, dll)| dll.base()).collect();
        let mut mapped = self.mapped.lock().unwrap_or_else(PoisonError::into_inner);
        mapped.retain(|(_, dll)| !bases.contains(&dll.base()));
        drop(mapped);
        for (_, dll) in fresh[..=refused].iter().rev() {
            unsafe { dll.detach() };
        }
        for (_, dll) in fresh {
            coroq_hle::runtime::forget_image(dll.base());
            unsafe { dll.unload() };
        }
    }
}

fn attach_in_order(fresh: &[(String, LoadedImage)]) -> Option<(usize, anyhow::Error)> {
    for (at, (name, dll)) in fresh.iter().enumerate() {
        if let Err(error) = unsafe { dll.attach() } {
            return Some((at, error.context(format!("attaching {name}"))));
        }
    }
    None
}

#[cfg(test)]
mod truekeys_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_goes_on_beside_gives_its_answer_or_its_failure_where_it_is_asked_for() {
        let here = std::thread::current().id();
        let answer = beside("beside", move || (std::thread::current().id() != here, Err::<(), _>("refused")));
        assert_eq!(answer(), (true, Err("refused")));
        let ends = beside("beside", || -> u32 { panic!("the work ends here") });
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(ends)).is_err());
    }

    #[test]
    fn a_title_that_does_not_read_is_named_as_before() {
        let (cfg, missing) = (coroq_base::Config::default(), std::path::PathBuf::from("no-such-folder/no-such-title.exe"));
        let said = format!("{:#}", stored_title(&missing, &cfg).unwrap_err());
        assert!(said.starts_with("reading no-such-folder/no-such-title.exe: "), "{said}");
    }
}
