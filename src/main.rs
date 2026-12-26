mod platform;

use std::{cell::RefCell, rc::Rc};

use quick_app_core::{AppCore, VibrationStrength as CoreVibrationStrength};

slint::include_modules!();

include!(concat!(env!("OUT_DIR"), "/quick_ui_model.rs"));

const INK: (u8, u8, u8) = (0, 0, 0);
const PAPER: (u8, u8, u8) = (255, 255, 255);
const PERCENT_MAX: f32 = 100.0;
const FPS_5: u32 = 5;
const FPS_15: u32 = 15;
const FPS_30: u32 = 30;
const FPS_60: u32 = 60;
const FPS_120: u32 = 120;

fn rgb((red, green, blue): (u8, u8, u8)) -> slint::Color {
    slint::Color::from_rgb_u8(red, green, blue)
}

fn apply_theme(ui: &QuickUiWindow, inverted: bool) {
    let (background, foreground) = if inverted { (PAPER, INK) } else { (INK, PAPER) };
    let (selected_background, selected_foreground) = (foreground, background);
    ui.set_theme_background(rgb(background));
    ui.set_theme_foreground(rgb(foreground));
    ui.set_theme_selected_background(rgb(selected_background));
    ui.set_theme_selected_foreground(rgb(selected_foreground));
}

fn map_sound(sound: QuickUiSound) -> quick_ui_backend::Sound {
    match sound {
        QuickUiSound::Select => quick_ui_backend::Sound::Select,
        QuickUiSound::Good => quick_ui_backend::Sound::GoodAction,
        QuickUiSound::Bad => quick_ui_backend::Sound::BadAction,
        QuickUiSound::Error => quick_ui_backend::Sound::Error,
    }
}

fn fps_limit_to_value(limit: FpsLimit) -> Option<u32> {
    match limit {
        FpsLimit::Ui5 => Some(FPS_5),
        FpsLimit::Ui15 => Some(FPS_15),
        FpsLimit::Ui30 => Some(FPS_30),
        FpsLimit::Ui60 => Some(FPS_60),
        FpsLimit::Ui120 => Some(FPS_120),
        FpsLimit::NotLimited => None,
    }
}

fn fps_limit_from_option(max_fps: Option<u32>) -> FpsLimit {
    match max_fps {
        Some(FPS_5) => FpsLimit::Ui5,
        Some(FPS_15) => FpsLimit::Ui15,
        Some(FPS_30) => FpsLimit::Ui30,
        Some(FPS_60) => FpsLimit::Ui60,
        Some(FPS_120) | Some(_) => FpsLimit::Ui120,
        None => FpsLimit::NotLimited,
    }
}

fn map_backend_vibration_strength(
    strength: CoreVibrationStrength,
) -> quick_ui_backend::VibrationStrength {
    match strength {
        CoreVibrationStrength::Weak => quick_ui_backend::VibrationStrength::Weak,
        CoreVibrationStrength::Normal => quick_ui_backend::VibrationStrength::Normal,
        CoreVibrationStrength::Strong => quick_ui_backend::VibrationStrength::Strong,
    }
}

fn map_ui_vibration_strength(strength: CoreVibrationStrength) -> VibroStrength {
    match strength {
        CoreVibrationStrength::Weak => VibroStrength::Weak,
        CoreVibrationStrength::Normal => VibroStrength::Normal,
        CoreVibrationStrength::Strong => VibroStrength::Strong,
    }
}

fn core_vibration_strength(strength: VibroStrength) -> CoreVibrationStrength {
    match strength {
        VibroStrength::Weak => CoreVibrationStrength::Weak,
        VibroStrength::Normal => CoreVibrationStrength::Normal,
        VibroStrength::Strong => CoreVibrationStrength::Strong,
    }
}

fn main() -> Result<(), slint::PlatformError> {
    let options = platform::options();
    quick_ui_backend::install(options)?;

    let ui = QuickUiWindow::new()?;
    install_quick_ui_hooks(&ui);
    let core = Rc::new(RefCell::new(AppCore::default()));
    {
        let core = core.borrow();
        apply_theme(&ui, core.inverted());
        ui.set_features_0_checked(core.sound_enabled());
        ui.set_features_1_checked(core.vibration_enabled());
        ui.set_master_volume_value((core.sound_volume() * f64::from(PERCENT_MAX)) as f32);
        ui.set_fps_limit_value(fps_limit_from_option(core.max_fps()).as_value());
        ui.set_vibro_strength_value(map_ui_vibration_strength(core.vibration_strength()).as_value());
    }

    ui.on_play_sound(|sound| {
        quick_ui_backend::play_sound(map_sound(sound));
        quick_ui_backend::vibrate();
    });
    ui.on_master_volume_changed({
        let core = core.clone();
        move |value| {
            core.borrow_mut()
                .set_sound_volume(f64::from(value) / f64::from(PERCENT_MAX));
            quick_ui_backend::set_sound_volume(core.borrow().sound_volume() as f32);
        }
    });
    ui.on_features_changed({
        let ui_weak = ui.as_weak();
        let core = core.clone();
        move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            let features = Features::from_flags([
                ui.get_features_0_checked(),
                ui.get_features_1_checked(),
            ]);
            {
                let mut core = core.borrow_mut();
                core.set_sound_enabled(features.sound_effects);
                core.set_vibration_enabled(features.vibration);
            }
            let core = core.borrow();
            quick_ui_backend::set_sound_enabled(core.sound_enabled());
            quick_ui_backend::set_vibration_enabled(core.vibration_enabled());
        }
    });
    ui.on_vibro_strength_changed({
        let core = core.clone();
        move |value| {
            if let Some(strength) = VibroStrength::from_value(value) {
                let strength = core_vibration_strength(strength);
                core.borrow_mut().set_vibration_strength(strength);
                quick_ui_backend::set_vibration_strength(map_backend_vibration_strength(
                    core.borrow().vibration_strength(),
                ));
            }
        }
    });
    ui.on_fps_limit_changed({
        let core = core.clone();
        move |value| {
            if let Some(limit) = FpsLimit::from_value(value) {
                core.borrow_mut().set_max_fps(fps_limit_to_value(limit));
                quick_ui_backend::set_max_fps(core.borrow().max_fps());
            }
        }
    });
    let history = Rc::new(RefCell::new(Vec::<String>::new()));
    ui.on_menu_requested({
        let ui_weak = ui.as_weak();
        let history = history.clone();
        move |target| {
            let Some(ui) = ui_weak.upgrade() else { return };
            let current = ui.get_active_menu().to_string();
            if target.as_str() == current || target.is_empty() {
                return;
            }
            history.borrow_mut().push(current);
            ui.set_active_menu(target);
            ui.set_can_go_back(true);
        }
    });
    ui.on_cancelled({
        let ui_weak = ui.as_weak();
        move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            let previous = history.borrow_mut().pop();
            if let Some(previous) = previous {
                ui.set_active_menu(previous.into());
                ui.set_can_go_back(!history.borrow().is_empty());
            }
        }
    });
    ui.on_invert_toggled({
        let ui_weak = ui.as_weak();
        let core = core.clone();
        move |checked| {
            core.borrow_mut().set_inverted(checked);
            if let Some(ui) = ui_weak.upgrade() {
                apply_theme(&ui, core.borrow().inverted());
            }
        }
    });
    ui.on_quit_triggered(|| {
        if let Err(error) = slint::quit_event_loop() {
            eprintln!("quit event loop: {error}");
        }
    });
    ui.run()
}
