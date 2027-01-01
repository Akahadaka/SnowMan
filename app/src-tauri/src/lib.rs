//! The commands the UI can call. The work itself is done in `app.rs` and below.

mod analyse;
mod app;
mod archive;
mod catalog;
mod crash_reports;
mod data_lock;
mod deploy;
mod error;
mod game;
mod game_index;
mod game_starter;
mod installations;
mod library;
mod logs;
mod merge;
mod model;
mod modio;
mod nexus_page;
mod option_notes;
mod pak;
mod pe;
mod profile_config;
mod profile_copies;
mod profile_updates;
mod proxy_loaders;
mod published_catalog;
mod reshade;
mod save_folder;
mod save_list;
mod save_manager;
mod save_store;
mod secrets;
mod sending_choice;
mod shared_imports;
mod telemetry;
mod unattended;

use app::{App, Event, SessionGame};
use crash_reports::{CrashReports, Report, UiError};
use data_lock::DataLock;
use error::{Context, Result};
use game::{Computer, Start};
use model::{
    AppState, AutoStart, CatalogPage, CatalogQuery, CatalogStatus, DeployPreview, ImportInspection,
    ImportResult, LogFile, LogText, ModDetails, ModVersions, ProfileCopy, SaveList, SavesStatus,
    Settings, SharedProfilePreview, StoreId, UpdateWay,
};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tauri::window::Color;
use tauri::{Emitter, Manager, RunEvent, State, WebviewWindowBuilder};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
use telemetry::{Outcome, StartMode, Telemetry};
use unattended::{Arguments, Need, Unattended, WindowsStart};

/// `base-100` of the app's themes in `tailwind.config.js`.
const DARK_BACKGROUND: Color = Color(0x1d, 0x23, 0x2a, 0xff);
const LIGHT_BACKGROUND: Color = Color(0xff, 0xff, 0xff, 0xff);

type Shared<'a> = State<'a, Arc<App>>;

/// Runs slow work away from the UI thread.
async fn background<T: Send + 'static>(
    app: &Shared<'_>,
    work: impl FnOnce(&App) -> Result<T> + Send + 'static,
) -> Result<T> {
    let app = Arc::clone(app);
    tauri::async_runtime::spawn_blocking(move || work(&app))
        .await
        .context(|| "Something went wrong inside SnowMan")?
}

#[tauri::command]
async fn get_state(app: Shared<'_>) -> Result<AppState> {
    background(&app, |a| Ok(a.state())).await
}

#[tauri::command]
async fn detect_games(app: Shared<'_>) -> Result<AppState> {
    background(&app, App::detect_games).await
}

#[tauri::command]
async fn select_installation(app: Shared<'_>, id: String) -> Result<AppState> {
    background(&app, move |a| a.select_installation(&id)).await
}

/// Also makes it the active one. A folder that is listed already is only made active.
#[tauri::command]
async fn add_installation(
    app: Shared<'_>,
    install_path: String,
    store: StoreId,
) -> Result<AppState> {
    background(&app, move |a| a.add_installation(&install_path, store)).await
}

/// For a game that the player has moved. Everything else about the installation stays.
#[tauri::command]
async fn change_installation_folder(
    app: Shared<'_>,
    id: String,
    install_path: String,
) -> Result<AppState> {
    background(&app, move |a| {
        a.change_installation_folder(&id, &install_path)
    })
    .await
}

#[tauri::command]
async fn remove_installation(app: Shared<'_>, id: String) -> Result<AppState> {
    background(&app, move |a| a.remove_installation(&id)).await
}

#[tauri::command]
async fn update_settings(app: Shared<'_>, settings: Settings) -> Result<AppState> {
    background(&app, |a| a.update_settings(settings)).await
}

#[tauri::command]
async fn create_profile(app: Shared<'_>, name: String) -> Result<AppState> {
    background(&app, move |a| {
        a.edit(|l| l.add_profile(&name, Vec::new()).map(|_| ()))
    })
    .await
}

#[tauri::command]
async fn rename_profile(app: Shared<'_>, id: String, name: String) -> Result<AppState> {
    background(&app, move |a| a.edit(|l| l.rename_profile(&id, &name))).await
}

#[tauri::command]
async fn duplicate_profile(app: Shared<'_>, id: String, name: String) -> Result<AppState> {
    background(&app, move |a| a.edit(|l| l.duplicate_profile(&id, &name))).await
}

#[tauri::command]
async fn delete_profile(app: Shared<'_>, id: String) -> Result<AppState> {
    background(&app, move |a| a.delete_profile(&id)).await
}

#[tauri::command]
async fn select_profile(app: Shared<'_>, id: String) -> Result<AppState> {
    background(&app, move |a| a.edit(|l| l.select_profile(&id))).await
}

#[tauri::command]
async fn export_profile(app: Shared<'_>, id: String) -> Result<String> {
    background(&app, move |a| a.export_profile(&id)).await
}

#[tauri::command]
async fn import_profile(app: Shared<'_>, code: String, name: String) -> Result<ImportResult> {
    background(&app, move |a| a.import_profile(&code, &name)).await
}

#[tauri::command]
async fn save_profile_file(app: Shared<'_>, id: String, path: String) -> Result<()> {
    background(&app, move |a| a.save_profile_file(&id, &path)).await
}

/// Updates a profile from a shared one. `drop` are the keys of own mods that a merge should not keep.
#[tauri::command]
async fn update_profile(
    app: Shared<'_>,
    code: String,
    id: String,
    way: UpdateWay,
    drop: Vec<String>,
) -> Result<ImportResult> {
    background(&app, move |a| a.update_profile(&code, &id, way, &drop)).await
}

#[tauri::command]
async fn list_profile_copies(app: Shared<'_>) -> Result<Vec<ProfileCopy>> {
    background(&app, |a| Ok(a.list_profile_copies())).await
}

/// Makes a new profile from an earlier copy.
#[tauri::command]
async fn restore_profile(app: Shared<'_>, copy: String, name: String) -> Result<ImportResult> {
    background(&app, move |a| a.restore_profile(&copy, &name)).await
}

/// Returns the code in a profile file.
#[tauri::command]
async fn read_profile_file(app: Shared<'_>, path: PathBuf) -> Result<String> {
    background(&app, move |_| App::read_profile_file(&path)).await
}

/// The code of a profile file that was opened from Explorer, once.
#[tauri::command]
async fn take_opened_profile(app: Shared<'_>) -> Result<Option<String>> {
    background(&app, App::take_opened_profile).await
}

#[tauri::command]
async fn inspect_profile(app: Shared<'_>, code: String) -> Result<SharedProfilePreview> {
    background(&app, move |a| a.inspect_profile(&code)).await
}

#[tauri::command]
async fn set_mod_enabled(app: Shared<'_>, key: String, enabled: bool) -> Result<AppState> {
    background(&app, move |a| a.set_enabled(&key, enabled)).await
}

#[tauri::command]
async fn set_all_enabled(app: Shared<'_>, enabled: bool) -> Result<AppState> {
    background(&app, move |a| {
        a.edit(|l| {
            l.set_all_enabled(enabled);
            Ok(())
        })
    })
    .await
}

#[tauri::command]
async fn set_mod_selection(
    app: Shared<'_>,
    key: String,
    selected: Option<Vec<String>>,
) -> Result<AppState> {
    background(&app, move |a| a.set_selection(&key, selected.as_deref())).await
}

#[tauri::command]
async fn move_mod(app: Shared<'_>, key: String, to_index: usize) -> Result<AppState> {
    background(&app, move |a| a.edit(|l| l.move_mod(&key, to_index))).await
}

#[tauri::command]
async fn remove_mod(app: Shared<'_>, key: String, everywhere: bool) -> Result<AppState> {
    background(&app, move |a| a.remove_mod(&key, everywhere)).await
}

#[tauri::command]
async fn set_mod_pinned(app: Shared<'_>, key: String, pinned: bool) -> Result<AppState> {
    background(&app, move |a| a.set_pinned(&key, pinned)).await
}

#[tauri::command]
async fn mod_versions(app: Shared<'_>, modio_id: i64) -> Result<ModVersions> {
    background(&app, move |a| Ok(a.mod_versions(modio_id))).await
}

/// `version` is what the list called it.
#[tauri::command]
async fn install_version(
    app: Shared<'_>,
    modio_id: i64,
    file_id: i64,
    version: String,
) -> Result<AppState> {
    background(&app, move |a| {
        a.install_version(modio_id, file_id, &version)
    })
    .await
}

#[tauri::command]
async fn install_modio(app: Shared<'_>, modio_id: i64) -> Result<AppState> {
    background(&app, move |a| a.install_modio(modio_id)).await
}

#[tauri::command]
async fn update_all(app: Shared<'_>) -> Result<ImportResult> {
    background(&app, App::update_all).await
}

#[tauri::command]
async fn import_local(
    app: Shared<'_>,
    path: String,
    replaces: Option<String>,
    page: String,
) -> Result<AppState> {
    background(&app, move |a| {
        a.import_local(&path, replaces.as_deref(), &page)
    })
    .await
}

/// What importing this file, which comes from this page, would mean. Imports nothing.
#[tauri::command]
async fn inspect_import(app: Shared<'_>, path: String, page: String) -> Result<ImportInspection> {
    background(&app, move |a| a.inspect_import(&path, &page)).await
}

/// Changes the page of an imported mod, or removes it if `page` is empty.
#[tauri::command]
async fn set_mod_page(app: Shared<'_>, key: String, page: String) -> Result<AppState> {
    background(&app, move |a| a.set_page(&key, &page)).await
}

#[tauri::command]
async fn import_game_mods(app: Shared<'_>) -> Result<ImportResult> {
    background(&app, App::import_game_mods).await
}

#[tauri::command]
async fn search_catalog(app: Shared<'_>, query: CatalogQuery) -> Result<CatalogPage> {
    background(&app, move |a| a.catalog.search(&query)).await
}

#[tauri::command]
async fn catalog_status(app: Shared<'_>) -> Result<CatalogStatus> {
    background(&app, |a| a.catalog.status()).await
}

#[tauri::command]
async fn sync_catalog(app: Shared<'_>) -> Result<CatalogStatus> {
    background(&app, |a| {
        a.sync_catalog()?;
        a.catalog.status()
    })
    .await
}

#[tauri::command]
async fn mod_details(app: Shared<'_>, modio_id: i64) -> Result<ModDetails> {
    background(&app, move |a| a.mod_details(modio_id)).await
}

#[tauri::command]
async fn set_api_key(app: Shared<'_>, api_key: String) -> Result<AppState> {
    background(&app, move |a| a.set_api_key(&api_key)).await
}

#[tauri::command]
async fn request_email_code(app: Shared<'_>, email: String) -> Result<()> {
    background(&app, move |a| a.request_email_code(&email)).await
}

#[tauri::command]
async fn exchange_email_code(app: Shared<'_>, email: String, code: String) -> Result<AppState> {
    background(&app, move |a| a.exchange_email_code(&email, &code)).await
}

#[tauri::command]
async fn sign_out(app: Shared<'_>) -> Result<AppState> {
    background(&app, App::sign_out).await
}

#[tauri::command]
async fn preview_deploy(app: Shared<'_>) -> Result<DeployPreview> {
    background(&app, App::preview_deploy).await
}

/// Resolves once the game has been told to start; the rest of the session arrives as events.
#[tauri::command]
async fn launch_game(app: Shared<'_>, modded: bool) -> Result<AppState> {
    let begun = background(&app, move |a| {
        let game = a.begin_session(modded)?;
        let result = start_game(&game.settings).map_err(|error| {
            a.note_start(&game, modded, Outcome::Failed);
            a.restore("The game could not be started.")
                .err()
                .map_or(error.clone(), |problem| format!("{error} {problem}"))
        });
        Ok((game, result.map(|()| a.state())))
    })
    .await;
    match begun {
        Ok((game, result)) => {
            // Also after a failure: it ends at once unless something is left to do.
            follow(Arc::clone(&app), game, modded);
            result
        }
        Err(error) => {
            let app = Arc::clone(&app);
            std::thread::spawn(move || app.finish_failed_start());
            Err(error)
        }
    }
}

fn follow(app: Arc<App>, game: SessionGame, modded: bool) {
    std::thread::spawn(move || app.follow_game(&game, modded, false));
}

/// Has the shared Mods folder tidied once the other game is closed, if that is what is left.
fn tidy_later(app: Arc<App>) {
    std::thread::spawn(move || app.finish_waiting());
}

fn start_game(settings: &Settings) -> Result<()> {
    if let Start::Address(url) = game::how_to_start(settings) {
        return tauri_plugin_opener::open_url(url, None::<&str>)
            .context(|| "The store client could not be opened");
    }
    let folders = game::folders(&settings.install_path)?;
    std::process::Command::new(folders.exe())
        .current_dir(&folders.bin)
        .spawn()
        .map(|_| ())
        .context(|| "SnowRunner could not be started")
}

#[tauri::command]
async fn restore_game(app: Shared<'_>) -> Result<AppState> {
    let result = background(&app, |a| a.restore("")).await;
    tidy_later(Arc::clone(&app));
    result
}

#[tauri::command]
async fn forget_session(app: Shared<'_>) -> Result<AppState> {
    background(&app, App::forget_session).await
}

#[tauri::command]
async fn open_folder(app: Shared<'_>, which: String, key: Option<String>) -> Result<()> {
    background(&app, move |a| {
        let path = a.folder(&which, key.as_deref())?;
        tauri_plugin_opener::open_path(path, None::<&str>).context(|| "The folder cannot be opened")
    })
    .await
}

#[tauri::command]
async fn open_url(url: String) -> Result<()> {
    if !url.starts_with("https://") {
        return Err("Only secure web addresses can be opened.".into());
    }
    tauri_plugin_opener::open_url(url, None::<&str>).context(|| "The browser cannot be opened")
}

#[tauri::command]
async fn list_logs(app: Shared<'_>) -> Result<Vec<LogFile>> {
    background(&app, |a| Ok(a.list_logs())).await
}

#[tauri::command]
async fn read_log(app: Shared<'_>, id: String) -> Result<LogText> {
    background(&app, move |a| a.read_log(&id)).await
}

/// Selects a log in Explorer, for example to attach it to a message.
#[tauri::command]
async fn show_log(app: Shared<'_>, id: String) -> Result<()> {
    background(&app, move |a| {
        tauri_plugin_opener::reveal_item_in_dir(a.log_path(&id)?)
            .context(|| "Explorer cannot be opened")
    })
    .await
}

/// Shows Steam's downloads, where a waiting update can be started.
#[tauri::command]
async fn open_steam_downloads() -> Result<()> {
    tauri_plugin_opener::open_url("steam://nav/downloads", None::<&str>)
        .context(|| "Steam cannot be opened")
}

#[tauri::command]
async fn list_saves(app: Shared<'_>, folder_id: Option<String>) -> Result<SaveList> {
    background(&app, move |a| Ok(a.list_saves(folder_id.as_deref()))).await
}

#[tauri::command]
async fn saves_status(app: Shared<'_>) -> Result<SavesStatus> {
    background(&app, |a| Ok(a.saves_status())).await
}

#[tauri::command]
async fn copy_last_save(app: Shared<'_>, folder_id: String, slot: u8) -> Result<String> {
    background(&app, move |a| a.copy_last_save(&folder_id, slot)).await
}

#[tauri::command]
async fn go_back_to_save(app: Shared<'_>, id: String) -> Result<SavesStatus> {
    background(&app, move |a| a.go_back_to_save(&id)).await
}

#[tauri::command]
async fn cancel_going_back(app: Shared<'_>) -> Result<SavesStatus> {
    background(&app, |a| Ok(a.cancel_going_back())).await
}

#[tauri::command]
async fn give_up_going_back(app: Shared<'_>) -> Result<()> {
    background(&app, App::give_up_going_back).await
}

#[tauri::command]
async fn name_save_copy(app: Shared<'_>, id: String, name: String) -> Result<()> {
    background(&app, move |a| a.name_save_copy(&id, &name)).await
}

#[tauri::command]
async fn delete_save_copy(app: Shared<'_>, id: String) -> Result<()> {
    background(&app, move |a| a.delete_save_copy(&id)).await
}

#[tauri::command]
async fn dismiss_save_notice(app: Shared<'_>) -> Result<SavesStatus> {
    background(&app, |a| Ok(a.dismiss_save_notice())).await
}

/// The notice about usage data and crash reports is on the page. It counts once the window is not minimised, which
/// the page cannot tell: WebView2 calls it visible all the same.
#[tauri::command]
async fn usage_notice_shown(app: Shared<'_>, window: tauri::WebviewWindow) -> Result<()> {
    background(&app, move |a| {
        while let Ok(is_minimised) = window.is_minimized() {
            if !is_minimised {
                a.telemetry.notice_shown();
                a.crash_reports.notice_shown();
                break;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        // Closed without being restored: the next window shows the notice again.
        Ok(())
    })
    .await
}

#[tauri::command]
async fn set_usage_data(app: Shared<'_>, enabled: bool) -> Result<AppState> {
    background(&app, move |a| a.set_usage_data(enabled)).await
}

#[tauri::command]
async fn set_crash_reports(app: Shared<'_>, enabled: bool) -> Result<AppState> {
    background(&app, move |a| a.set_crash_reports(enabled)).await
}

/// An error that nothing in the window has caught.
#[tauri::command]
fn report_ui_error(app: Shared<'_>, error: UiError) {
    if let Some(report) = Report::of_ui(error) {
        app.crash_reports.report(report);
    }
}

fn own_program() -> Result<PathBuf> {
    std::env::current_exe().context(|| "SnowMan does not know where it is installed")
}

fn describe_auto_start(app: &App) -> Result<AutoStart> {
    Ok(AutoStart {
        steam_launch_option: if app.has_steam_game() {
            unattended::steam_launch_option(&own_program()?)
        } else {
            String::new()
        },
        is_started_with_windows: WindowsStart::new(&app.data).is_on(),
        epic_starters: app.epic_starters(),
    })
}

#[tauri::command]
async fn auto_start(app: Shared<'_>) -> Result<AutoStart> {
    background(&app, describe_auto_start).await
}

#[tauri::command]
async fn start_with_windows(
    app: Shared<'_>,
    watchman: State<'_, Watchman>,
    enabled: bool,
) -> Result<AutoStart> {
    let described = background(&app, move |a| {
        WindowsStart::new(&a.data).set(&own_program()?, enabled)?;
        describe_auto_start(a)
    })
    .await?;
    // Otherwise the one that already waits without a window would do so until the player signs out.
    let mut watchman = watchman.lock().unwrap_or_else(PoisonError::into_inner);
    watchman.set_stay(enabled);
    Ok(described)
}

/// For an installation from Epic: whether the game starts SnowMan, wherever the player starts it.
#[tauri::command]
async fn start_with_game(
    app: Shared<'_>,
    installation_id: String,
    is_wanted: bool,
) -> Result<AutoStart> {
    background(&app, move |a| {
        a.start_with_game(&installation_id, is_wanted, &own_program()?)?;
        describe_auto_start(a)
    })
    .await
}

/// Brings the window to the front, or makes one if SnowMan runs without.
fn show_main_window(handle: &tauri::AppHandle) {
    let Some(window) = handle.get_webview_window("main") else {
        // On the thread that handles windows this would wait for itself.
        let handle = handle.clone();
        std::thread::spawn(move || {
            let is_open = create_main_window(&handle).is_ok();
            if let Some(app) = handle.try_state::<Arc<App>>().filter(|_| is_open) {
                app.note_opening(StartMode::Window);
            }
        });
        return;
    };
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
}

type Watchman = Mutex<Unattended>;

/// Whether SnowMan has nothing left to do.
fn may_quit(handle: &tauri::AppHandle, has_window: bool) -> bool {
    let (Some(app), Some(watchman)) = (
        handle.try_state::<Arc<App>>(),
        handle.try_state::<Watchman>(),
    ) else {
        return true;
    };
    let mut watchman = watchman.lock().unwrap_or_else(PoisonError::into_inner);
    let need = Need {
        has_window,
        is_playing: app.is_playing(),
        has_save_work: app.has_save_work(),
    };
    watchman.may_quit(need, Instant::now())
}

/// Ends SnowMan once its window is closed and its work is done.
fn quit_when_done(handle: &tauri::AppHandle) {
    loop {
        std::thread::sleep(Duration::from_secs(2));
        if may_quit(handle, handle.get_webview_window("main").is_some()) {
            handle.exit(0);
        }
    }
}

/// Creates the window with its colour, because the web page needs a few seconds to paint the first time.
fn create_main_window(handle: &tauri::AppHandle) -> tauri::Result<()> {
    let background = if prefers_light_theme() {
        LIGHT_BACKGROUND
    } else {
        DARK_BACKGROUND
    };
    for config in &handle.config().app.windows {
        WebviewWindowBuilder::from_config(handle, config)?
            .background_color(background)
            .build()?;
    }
    Ok(())
}

/// The setting behind `prefers-color-scheme`. Tauri only knows the theme of a window that exists.
#[cfg(windows)]
fn prefers_light_theme() -> bool {
    // Windows is light when the value is missing.
    winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize")
        .and_then(|key| key.get_value::<u32, _>("AppsUseLightTheme"))
        .map_or(true, |value| value != 0)
}

#[cfg(not(windows))]
fn prefers_light_theme() -> bool {
    false
}

/// Lets a developer try things without touching their own mods.
fn sandbox() -> Option<PathBuf> {
    std::env::var_os("SNOWMAN_DATA_DIR").map(PathBuf::from)
}

/// Where usage data or crash reports go. The address of a release is not for a sandbox, whose data would be
/// counted as another player.
fn sending_address(
    is_sandbox: bool,
    of_build: Option<&str>,
    of_start: Option<String>,
) -> Option<String> {
    let address = if is_sandbox {
        of_start
    } else {
        of_build.map(String::from)
    };
    address.filter(|a| !a.trim().is_empty())
}

fn data_folder(handle: &tauri::AppHandle) -> Result<PathBuf> {
    sandbox().map_or_else(
        || {
            let folder = handle.path().app_data_dir();
            folder.context(|| "Windows has no application data folder")
        },
        Ok,
    )
}

/// How long a SnowMan that is quitting gets before the next one gives up.
const QUITTING: Duration = Duration::from_secs(5);

/// Says why nothing opens, and quits.
fn say_that_snowman_runs(handle: &tauri::AppHandle) {
    let owner = handle.clone();
    handle
        .dialog()
        .message("SnowMan is already running, perhaps as administrator. Close it first, or sign out of Windows if you cannot find it.")
        .title("SnowMan")
        .kind(MessageDialogKind::Warning)
        .show(move |_| owner.exit(0));
}

/// Made as early as possible, to hear of what fails during the start as well.
fn create_crash_reports(data: &Path) -> CrashReports {
    let address = sending_address(
        sandbox().is_some(),
        // Only the release workflow sets it.
        option_env!("SNOWMAN_SENTRY_DSN"),
        std::env::var("SNOWMAN_SENTRY_DSN").ok(),
    );
    let reports = CrashReports::new(data, address);
    reports.listen_for_panics();
    reports
}

fn create_app(
    handle: &tauri::AppHandle,
    data: PathBuf,
    crash_reports: CrashReports,
) -> Result<Arc<App>> {
    let service = match sandbox() {
        Some(folder) => format!("SnowMan ({})", folder.display()),
        None => "SnowMan".into(),
    };
    let documents = handle.path().document_dir().unwrap_or_default();
    let events = handle.clone();
    let address = sending_address(
        sandbox().is_some(),
        // Only the release workflow sets it.
        option_env!("SNOWMAN_USAGE_URL"),
        std::env::var("SNOWMAN_USAGE_URL").ok(),
    );
    let telemetry = Telemetry::new(&data, address);
    App::new(
        data,
        documents,
        service,
        Computer::default(),
        telemetry,
        crash_reports,
        Box::new(move |event| {
            // Fails only while the window is closing, when nobody is listening any more.
            let _ = match event {
                Event::State(state) => events.emit("state-changed", state),
                Event::Progress(progress) => events.emit("progress", progress),
                Event::ProfileOpened => events.emit("profile-opened", ()),
                Event::Saves(status) => events.emit("saves-changed", status),
            };
        }),
    )
    .map(Arc::new)
}

/// What the uninstaller asks for. It needs neither a window nor the data for itself, so it works beside a
/// SnowMan that runs.
fn remove_starters(identifier: &str) -> Result<()> {
    let program = own_program()?;
    let user = std::env::var_os("APPDATA").map(|folder| PathBuf::from(folder).join(identifier));
    let mut folders = sandbox()
        .or(user)
        .map_or(Vec::new(), |data| game_starter::list_folders(&data));
    // The list is missing if another user uninstalls. A sandbox never touches the real games by itself.
    if sandbox().is_none() {
        let found = game::detect(Path::new(""));
        folders.extend(found.into_iter().map(|game| game.install_path));
    }
    game_starter::remove_all(&folders, &program);
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let context = tauri::generate_context!();
    let arguments = Arguments::read(std::env::args_os().skip(1).map(PathBuf::from));
    if arguments.must_remove_starters {
        // The uninstaller goes on whatever happens.
        let _ = remove_starters(&context.config().identifier);
        return;
    }
    tauri::Builder::default()
        // Two copies would both try to change the game.
        .plugin(tauri_plugin_single_instance::init(
            |handle, arguments, folder| {
                // The first argument is the program itself.
                let arguments = Arguments::read(arguments.iter().skip(1).map(PathBuf::from));
                if let Some(watchman) = handle.try_state::<Watchman>() {
                    let mut watchman = watchman.lock().unwrap_or_else(PoisonError::into_inner);
                    watchman.join(&arguments, Instant::now());
                }
                if let Some(app) = handle.try_state::<Arc<App>>() {
                    let folder = PathBuf::from(folder);
                    app.open_profile_file(arguments.files.iter().map(|file| folder.join(file)));
                }
                if !arguments.is_background {
                    show_main_window(handle);
                }
            },
        ))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(move |tauri| {
            let data = data_folder(tauri.handle())?;
            // Usually another SnowMan was found before this. It cannot be if it runs as administrator.
            let Some(lock) = DataLock::take(&data, QUITTING)? else {
                if arguments.is_background {
                    tauri.handle().exit(0);
                } else {
                    say_that_snowman_runs(tauri.handle());
                }
                return Ok(());
            };
            tauri.manage(lock);
            let crash_reports = create_crash_reports(&data);
            if !arguments.is_background {
                create_main_window(tauri.handle())?;
            }
            let app = create_app(tauri.handle(), data, crash_reports)?;
            tauri.manage(Arc::clone(&app));
            tauri.manage(Mutex::new(Unattended::new(&arguments, Instant::now())));
            // Before the threads below, which can note something too.
            app.note_opening(if arguments.is_background {
                StartMode::Background
            } else {
                StartMode::Window
            });
            app.open_profile_file(arguments.files.into_iter());
            let handle = tauri.handle().clone();
            std::thread::spawn(move || quit_when_done(&handle));
            let saves = Arc::clone(&app);
            std::thread::spawn(move || saves.watch_saves());
            let updates = Arc::clone(&app);
            std::thread::spawn(move || updates.watch_game());
            let catalog = Arc::clone(&app);
            std::thread::spawn(move || catalog.refresh_old_catalog());
            std::thread::spawn(move || {
                // Installing a new version removes the entry.
                let renewed =
                    own_program().and_then(|program| WindowsStart::new(&app.data).renew(&program));
                if let Err(error) = renewed {
                    app.log(&error);
                }
                app.finish_interrupted_session();
                match own_program() {
                    Ok(program) => app.renew_starters(&program),
                    Err(error) => app.log(&error),
                }
                app.clean_up();
                app.renew_old_plans();
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            detect_games,
            select_installation,
            add_installation,
            change_installation_folder,
            remove_installation,
            update_settings,
            create_profile,
            rename_profile,
            duplicate_profile,
            delete_profile,
            select_profile,
            export_profile,
            import_profile,
            update_profile,
            list_profile_copies,
            restore_profile,
            save_profile_file,
            read_profile_file,
            take_opened_profile,
            inspect_profile,
            set_mod_enabled,
            set_all_enabled,
            set_mod_selection,
            set_mod_pinned,
            mod_versions,
            install_version,
            move_mod,
            remove_mod,
            install_modio,
            update_all,
            import_local,
            inspect_import,
            set_mod_page,
            import_game_mods,
            search_catalog,
            catalog_status,
            sync_catalog,
            mod_details,
            set_api_key,
            request_email_code,
            exchange_email_code,
            sign_out,
            preview_deploy,
            launch_game,
            restore_game,
            forget_session,
            open_folder,
            open_url,
            open_steam_downloads,
            list_logs,
            read_log,
            show_log,
            list_saves,
            saves_status,
            copy_last_save,
            go_back_to_save,
            cancel_going_back,
            give_up_going_back,
            name_save_copy,
            delete_save_copy,
            dismiss_save_notice,
            auto_start,
            start_with_windows,
            start_with_game,
            usage_notice_shown,
            set_usage_data,
            set_crash_reports,
            report_ui_error
        ])
        .build(context)
        .expect("SnowMan could not be started")
        .run(|handle, event| {
            // The last window was closed. A code means that SnowMan itself wants to quit.
            if let RunEvent::ExitRequested {
                code: None, api, ..
            } = event
            {
                if !may_quit(handle, false) {
                    api.prevent_exit();
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sandbox_never_sends_to_the_address_of_the_release() {
        let release = Some("https://release.invalid");
        let own = || Some("http://127.0.0.1:1".to_string());
        assert_eq!(sending_address(true, release, None), None);
        assert_eq!(sending_address(true, release, own()), own());
        assert_eq!(sending_address(true, release, Some(String::new())), None);
        assert_eq!(sending_address(false, release, own()).as_deref(), release);
        // A build without an address, which a secret that is not set makes an empty one.
        assert_eq!(sending_address(false, None, own()), None);
        assert_eq!(sending_address(false, Some(""), own()), None);
    }
}
