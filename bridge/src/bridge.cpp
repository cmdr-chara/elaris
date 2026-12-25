#include <LibGamepad/SDLGamepadSource.h>
#include <LibRequests/RequestControlClient.h>
#include <LibWebView/GamepadManager.h>
#include <LibWebView/RequestServerManager.h>
#include <LibWebView/WebContentClient.h>
#include <LibWebView/WebContentPage.h>

#include <cmath>
#include <filesystem>
#include <limits>
#include <optional>
#include <sys/stat.h>
#include <sys/types.h>
#include <unistd.h>

#include "session_directory.h"

#ifdef ELARIS_BUILD_SMOKE_TESTS
#include <LibHTTP/Cookie/ParsedCookie.h>
#include <LibWebView/HSTSStore.h>

#include <signal.h>
#include <sqlite3.h>

#include "../tests/private_session.h"
#endif
#include <elaris_ladybird.h>

#include "private_downloads.h"
#if defined(AK_OS_MACOS)
#include "resize_macos.h"
#endif
#if defined(AK_OS_LINUX) && defined(USE_VULKAN_DMABUF_IMAGES)
#include "presentation_gpu_linux.h"
#endif

#include <AK/ByteString.h>
#include <AK/HashMap.h>
#include <AK/JsonArray.h>
#include <AK/JsonObject.h>
#include <AK/LexicalPath.h>
#include <AK/OwnPtr.h>
#include <AK/String.h>
#include <AK/Utf16String.h>

#include <LibCore/EventLoop.h>
#include <LibCore/GeolocationProvider.h>
#include <LibCore/Process.h>
#include <LibCore/Promise.h>
#include <LibCore/StandardPaths.h>
#include <LibCore/System.h>
#include <LibCore/Timer.h>
#include <LibFileSystem/FileSystem.h>
#include <LibGfx/Bitmap.h>
#include <LibGfx/SharedImageBuffer.h>
#include <LibGfx/SystemTheme.h>
#include <LibHTTP/Header.h>
#include <LibURL/Parser.h>
#include <LibURL/URL.h>
#include <LibUnicode/DisplayNames.h>
#include <LibWebCommon/HTML/ColorPickerUpdateState.h>
#include <LibWebCommon/Loader/ContentBlocking.h>
#include <LibWebCommon/Loader/DownloadFilename.h>
#include <LibWebCommon/Page/InputEvent.h>
#include <LibWebCommon/PixelUnits.h>
#include <LibWebCommon/UIEvents/KeyCode.h>
#include <LibWebCommon/WebView/AccessibilityNodeData.h>
#include <LibWebCommon/WebView/ConsoleOutput.h>
#include <LibWebCommon/WebView/Utilities.h>
#include <LibWebView/AccessibilityTreeManager.h>
#include <LibWebView/Application.h>
#include <LibWebView/AuthenticationStore.h>
#include <LibWebView/BrowsingSession.h>
#include <LibWebView/CanonicalDocument.h>
#include <LibWebView/CanonicalTraversable.h>
#include <LibWebView/ContextMenuRequest.h>
#include <LibWebView/CookieJar.h>
#include <LibWebView/Extension.h>
#include <LibWebView/ExtensionActions.h>
#include <LibWebView/ExtensionMenus.h>
#include <LibWebView/ExtensionPopup.h>
#include <LibWebView/ExtensionRegistry.h>
#include <LibWebView/ExtensionSidebar.h>
#include <LibWebView/ExtensionTabs.h>
#include <LibWebView/ExtensionToolbarIcons.h>
#include <LibWebView/FileDownloader.h>
#include <LibWebView/HeadlessWebView.h>
#include <LibWebView/NowPlayingInfo.h>
#include <LibWebView/PageBackingStores.h>
#include <LibWebView/PageHost.h>
#include <LibWebView/PageTranslation.h>
#include <LibWebView/PermissionManager.h>
#include <LibWebView/ProcessManager.h>
#include <LibWebView/ProcessSnapshot.h>
#include <LibWebView/SessionHistory.h>
#include <LibWebView/Settings.h>
#include <LibWebView/URL.h>
#include <LibWebView/Utilities.h>
#include <LibWebView/WebWorkerClient.h>
#include <LibWebView/WorkerAgentManager.h>

#if defined(ELARIS_HAS_TRANSLATOR)
#include <UI/Qt/TranslatorMac.h>
#endif
#if defined(AK_OS_MACOS)
#include <UI/Qt/CaptureAuthorizerMacOS.h>

#include "frame_blitter_macos.h"
#include "notification_backend_macos.h"
#include "spell_checker_macos.h"
#elif defined(AK_OS_LINUX)
#include <LibWebView/NotificationBackendFreedesktop.h>
#endif

#include <algorithm>
#include <array>
#include <cerrno>
#include <charconv>
#include <cmath>
#include <cstdlib>
#include <cstring>
#include <deque>
#include <map>
#include <memory>
#include <set>
#include <string>
#include <string_view>
#include <thread>
#include <unistd.h>
#include <utility>
#include <vector>

#include "external_url_handler.h"
#include "passkey/passkey_prompter.h"
#include "peek_disposition.h"
#include "snapshot.h"

#if defined(AK_OS_MACOS)
#include <memory>
#include <vector>

#include "media_controls.h"
#include "picture_in_picture.h"
#endif
#include <LibCompositing/PictureInPictureControls.h>
#include <LibWebView/PictureInPictureManager.h>

static Core::EventLoop* s_event_loop;
static std::thread::id s_event_loop_thread;
static Optional<AK::ByteString> s_download_directory_override;

static ErrorOr<AK::LexicalPath> unique_download_path(AK::ByteString const& directory, AK::String const& file);
static std::string to_utf8(URL::URL const& url);

// clang-format off
#include "bridge/application.inc"
#include "bridge/web_view.inc"

class ElarisDownloadObserver;

struct ElarisLadybird {
    struct PendingClear {
        std::filesystem::path marker;
        ClearCategory category;
        std::set<uint64_t> children{};
    };
    std::map<uint64_t, std::unique_ptr<Elaris::SessionRoots>> roots{};
    std::map<uint64_t, PendingClear> clearing{};
    std::map<uint64_t, std::set<uint64_t>> closing_children{};
    std::map<uint64_t, NonnullRefPtr<WebView::BrowsingSession>> sessions{};
    std::map<uint64_t, std::unique_ptr<ElarisDownloadObserver>> session_downloads{};
    WeakPtr<WebView::BrowsingSession> private_generation{};
    std::set<uint64_t> retiring_private_children{};
    // The partial files of the live private generation, and nothing else.
    std::unique_ptr<Elaris::PrivateDownloads> private_downloads{};
    bool resetting_private{};
    ElarisLadybirdEventCallback callback{};
    void* context{};
    std::thread::id owner_thread;
    std::vector<ElarisLadybirdView*> views;
    RefPtr<Core::Timer> playback_timer{};
    bool playback_dirty{};
    std::unique_ptr<ElarisDownloadObserver> download_observer;
    // A delayed reply must never match a replacement view reusing the host tab ID.
    uint64_t next_request{};
    bool permissions_initialized{};
    // Elaris's browser defaults. Ladybird only prompts when a site has no decision, so a blocked default
    // turns that prompt into a silent refusal and leaves explicit site exceptions in charge.
    std::set<Web::Permissions::PermissionName> blocked_by_default;
    // The same defaults for a native session opened for another profile. A session with no entry has no policy
    // yet, which blocks every prompt rather than letting it through.
    std::map<uint64_t, std::set<Web::Permissions::PermissionName>> session_blocked;
    // The one native private session serves a single profile at a time. While that profile's own defaults are set
    // they replace `blocked_by_default` for private views, and they end with the private generation.
    std::optional<std::set<Web::Permissions::PermissionName>> private_blocked;
    // Temporary host choices applied only to private views, never to Ladybird's profile settings.
    AK::HashMap<AK::String, bool> private_force_dark_overrides;
    // Force dark for a native session opened for another profile, which never follows the engine's own setting.
    struct ForceDark {
        bool enabled{};
        AK::HashMap<AK::String, bool> overrides;
    };
    std::map<uint64_t, ForceDark> session_force_dark;
    // The view with system focus, which receives application-level error notices.
    ElarisLadybirdView* focused_view{};
    ElarisLadybirdView* last_active_extension_view{};
#if defined(AK_OS_MACOS)
    // Media keys and Now Playing. Commands reach the owner thread only while `media_link` is live.
    std::shared_ptr<OwnerLink> media_link;
    AK::OwnPtr<Elaris::MediaControls> media_controls;
#endif
};

struct PendingPageDialog {
    uint64_t id{};
    ElarisLadybirdDialogKind kind{};
    std::string message;
    Utf16String prompt_text;
    AK::Function<void(bool)> before_unload;
};

enum class FormPicker { None, File, Color, Date, Select, Datalist };

static ElarisLadybirdEventKind picker_event(FormPicker picker) {
    return picker == FormPicker::Datalist ? ELARIS_LADYBIRD_DATALIST : ELARIS_LADYBIRD_FORM_PICKER;
}

struct PendingPermission {
    uint64_t id;
    Web::HTML::CrossProcessId document;
    WebView::PermissionPromptRequest request;
    uint64_t generation;
    WebView::PermissionPromptCallback reply;
    std::string requesting_origin;
};

struct ElarisLadybirdView {
    ElarisLadybird* bridge{};
    uint64_t id{};
    AK::NonnullOwnPtr<ElarisWebView> view;
    Optional<WebView::NowPlayingState> playback{};
    double playback_second{-1};
    Gfx::IntSize copied_size{};
    uint64_t menu_request{};
    Optional<Web::HTML::PreparedNavigationDescriptor> menu_target{};
    std::map<uint64_t, Web::HTML::PreparedNavigationDescriptor> pending_tabs{};
    // ViewImplementation reports find callbacks in the order its page IPC handles requests.
    std::deque<uint64_t> pending_find_requests{};
    RefPtr<Core::Timer> element_pick_wait{};
    bool hovering_element { false };
    Vector<Web::UniqueNodeID> picked_nodes{};
    PendingPageDialog dialog{};
    uint64_t authentication_token{};
    uint64_t authentication_id{};
    bool page_covered{};
    bool extensions_dirty{};
    ElarisExtensionPrompt extension_prompt{};
    uint64_t extension_request{};
    uint64_t extension_token{};
    Optional<u64> extension_owner{};
    bool extension_ready{};
    ElarisLadybirdView* sidebar_source{};
    uint64_t sidebar_request{};
    bool sidebar_closing{};
    FormPicker picker{FormPicker::None};
    uint64_t picker_id{};
    uint64_t select_request_id{};
    Optional<Web::HTML::CrossProcessId> picker_document{};
    std::vector<uint32_t> picker_options{};
    bool picker_allows_multiple{};
    bool menu_image_copyable{};
    double page_zoom{1.0};
    bool web_fullscreen{};
    uint64_t fullscreen_start_serial{};
    // Runs while a page that entered or left fullscreen is still laying out for it; see await_fullscreen_layout.
    RefPtr<Core::Timer> fullscreen_wait{};
    RefPtr<Core::Timer> fullscreen_probe{};
    // Runs from when the page asks to enter or leave fullscreen until it is given the size for it, or none came.
    RefPtr<Core::Timer> fullscreen_size_wait{};
    // A file drag from another app has started in this view and has not yet dropped or left.
    bool file_drag_started{};
    Web::DevicePixelPoint screen_origin{};
    std::deque<PendingPermission> permissions{};
    ElarisLadybirdView* popup_source{};
    uint64_t popup_request{};
    bool popup_closed{};
    bool activate_on_adoption{};
    // The host asked for this page's source, so the blank tab Ladybird opens next holds it.
    bool source_requested{};
    // Ladybird asks about one external link at a time per view and waits for this reply.
    struct {
        uint64_t id{};
        int32_t kind{};
        std::string url;
        std::string origin;
        std::string application;
        AK::Function<void(bool)> reply;
    } external_url{};
    bool accessibility{};
    // Holds the page's accessibility tree, which arrives with each node's bounds relative to its parent's.
    WebView::AccessibilityTreeManager accessibility_tree{};
    // Set once the whole tree has been asked for again, until it arrives; changes to the old tree are dropped
    // meanwhile.
    bool accessibility_whole_tree_pending{};
    // A Picture-in-Picture window's own view. Rust never sees it, and media keys leave it out.
    bool picture_in_picture{};
    // The translation state last reported, so only changes are sent.
    std::string translation_state{};
    // Elaris asked to put the tab to sleep; any other discard request, such as from Ladybird's own discarder, is
    // declined.
    bool discard_requested_by_host{};
    bool discard_for_memory_pressure{};
    // The user asked for this sleep, so only a visible tab stays loaded.
    bool discard_forced{};
    // Snapshot replies outlive navigation and may outlive this handle's reusable host id.
    std::shared_ptr<uint64_t> snapshot_generation{std::make_shared<uint64_t>(0)};
    // Declared last so it is destroyed first, while the view it unhooks from is still alive.
    std::unique_ptr<Elaris::PasskeyPrompter> passkeys{};
};

// Answers elaris_ladybird_discard; a tab kept loaded carries Ladybird's reasons in request_id.
static void emit_discard(ElarisLadybirdView& handle, bool kept) {
    if (!handle.bridge->callback)
        return;
    auto reason = handle.discard_for_memory_pressure ? WebView::ViewImplementation::DiscardReason::MemoryPressure
                                                     : WebView::ViewImplementation::DiscardReason::Inactivity;
    ElarisLadybirdEvent event{};
    event.kind = ELARIS_LADYBIRD_DISCARD;
    event.view_id = handle.id;
    event.text = "";
    event.value = kept;
    event.request_id = kept ? 0 : to_underlying(handle.view->discard_blockers(reason, MonotonicTime::now()));
    handle.bridge->callback(handle.bridge->context, &event);
}

// What a sleeping tab had, kept until the tab wakes or closes: its session history, and the state Ladybird keeps for
// it, such as its sessionStorage.
// Ladybird's Vector has a zero-length inline buffer when it has no inline capacity. GCC's -Wpedantic rejects that
// inside a struct, though Ladybird's own compilers accept it, so silence only this struct on GCC.
#if defined(__GNUC__) && !defined(__clang__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wpedantic"
#endif
struct DiscardedTab {
    WeakPtr<WebView::BrowsingSession> session;
    WebView::SessionHistorySnapshot history;
    u64 state_id{};
    // A load from the address bar that had not committed, which the history doesn't have yet.
    Optional<URL::URL> pending_load;
};
#if defined(__GNUC__) && !defined(__clang__)
#pragma GCC diagnostic pop
#endif
static std::map<uint64_t, DiscardedTab> s_discarded_tabs;

// Ladybird holds the sessionStorage snapshot independently of the session and its views.
static void forget_retired_tabs() {
    std::erase_if(s_discarded_tabs, [](auto const& entry) {
        auto const& tab = entry.second;
        if (tab.session && !tab.session->retired())
            return false;
        WebView::ViewImplementation::forget_state_of_discarded_tab(tab.state_id);
        return true;
    });
}

static AK::OwnPtr<ElarisApplication> s_application;
static thread_local std::string s_last_error;

namespace {

// Ladybird's bundled Serenity theme uses a rust-colored selection wash. Keep Elaris page
// selections blue, with a lighter variant for dark pages.
// The host sets these from its accent (elaris_ladybird_set_selection_colors).
Gfx::Color s_light_selection_color{0xb3, 0xd7, 0xff};
Gfx::Color s_dark_selection_color{0x60, 0xa5, 0xfa, 0x99};

// Rune's image cache rejects any side over 8192 pixels, which Copy Image could not
// copy, so the menu only keeps images it can actually put on the clipboard.

void apply_selection_colors(Gfx::SystemTheme& theme) {
    theme.color[(int)Gfx::ColorRole::Selection] = s_light_selection_color.value();
    theme.color[(int)Gfx::ColorRole::LightSelection] = s_light_selection_color.value();
    theme.color[(int)Gfx::ColorRole::DarkSelection] = s_dark_selection_color.value();
}

// Ladybird's default theme with Elaris's selection colours.
ErrorOr<Core::AnonymousBuffer> load_page_theme() {
    auto theme_path = AK::LexicalPath::join(WebView::s_ladybird_resource_root, "themes"sv, "Default.ini"sv);
    auto theme = TRY(Gfx::load_system_theme(theme_path.string()));
    apply_selection_colors(*theme.data<Gfx::SystemTheme>());
    return theme;
}

} // namespace

#include "bridge/download_observer.inc"

static int32_t fail(char const* message) {
    s_last_error = message;
    return -1;
}

static int32_t succeed() {
    s_last_error.clear();
    return 0;
}

// Ladybird's event loop and views belong to the thread that initialized the bridge; only waking is safe elsewhere.
static bool on_owner_thread(ElarisLadybird const* bridge) {
    return bridge->owner_thread == std::this_thread::get_id();
}

static void emit(ElarisLadybirdView const* view, ElarisLadybirdEventKind kind, std::string text = {}, int32_t value = 0,
                 uint64_t request_id = 0) {
    if (!view->bridge->callback)
        return;
    ElarisLadybirdEvent event{};
    event.kind = kind;
    event.view_id = view->id;
    event.text = text.c_str();
    event.value = value;
    event.request_id = request_id;
    view->bridge->callback(view->bridge->context, &event);
}

#include "bridge/translation.inc"
#include "bridge/fullscreen.inc"
#include "bridge/external_requests.inc"
#include "bridge/accessibility.inc"

void ElarisApplication::display_error_dialog(AK::StringView message) const {
    auto* view = host ? host->focused_view : nullptr;
    if (!view || !view->id) {
        warnln("{}", message);
        return;
    }
    show_external_url(*view, 2, std::string{message.characters_without_null_termination(), message.length()}, {}, {},
                      {});
}

#include "bridge/permissions.inc"
#include "bridge/bitmaps.inc"
#include "bridge/playback.inc"

static std::string to_utf8(AK::Utf16String const& value) {
    auto utf8 = value.to_utf8();
    return {reinterpret_cast<char const*>(utf8.bytes().data()), utf8.bytes().size()};
}

#include "bridge/dialogs.inc"

static std::string to_utf8(URL::URL const& url) {
    auto utf8 = url.to_string().to_byte_string();
    return {utf8.characters(), utf8.length()};
}

void ElarisApplication::open_navigation_in_new_tab(Web::HTML::PreparedNavigationDescriptor navigation,
                                                   Web::HTML::ActivateTab activate,
                                                   WebView::ViewImplementation const* source) const {
    // Only registered Elaris views receive input. Auxiliary headless views have no Elaris tab.
    if (!host)
        return;
    for (auto* handle : host->views) {
        if (handle->view.ptr() == source) {
            handle->view->on_open_tab(AK::move(navigation), activate);
            return;
        }
    }
}

#include "bridge/media_controls.inc"
#include "bridge/startup.inc"
#include "bridge/downloads.inc"
#include "bridge/create_view.inc"
#include "bridge/picture_in_picture.inc"
#include "extensions.inc"
#include "bridge/popups.inc"
#include "bridge/browsing_data.inc"
#include "bridge/processes.inc"
#include "bridge/site_settings.inc"
#include "bridge/sessions.inc"
#include "bridge/session_probes.inc"
#include "bridge/view_actions.inc"
#include "bridge/page_commands.inc"
#include "bridge/element_picker.inc"
#include "bridge/frames.inc"
#include "bridge/input.inc"
// clang-format on

extern "C" int32_t elaris_ladybird_set_color_scheme(ElarisLadybird* bridge, int32_t dark) {
    if (!bridge || !s_application)
        return fail("Ladybird is not initialized");
    if (!on_owner_thread(bridge))
        return fail("the colour scheme must change on the initialization thread");
    // A view's own scheme is replaced by this setting whenever a page attaches to it, so the setting is what lasts.
    auto& settings = WebView::Application::settings();
    auto appearance = settings.appearance();
    auto scheme = dark ? WebView::ThemePreference::Dark : WebView::ThemePreference::Light;
    if (appearance.website_color_scheme != scheme) {
        appearance.website_color_scheme = scheme;
        settings.set_appearance(appearance);
    }
    return succeed();
}

extern "C" int32_t elaris_ladybird_set_selection_colors(ElarisLadybird* bridge, uint32_t light, uint32_t dark) {
    if (!bridge || !s_application)
        return fail("Ladybird is not initialized");
    if (!on_owner_thread(bridge))
        return fail("selection colours must change on the initialization thread");
    // Gfx::Color's value is 0xAARRGGBB, which its from_bgra names by byte order in memory.
    auto light_color = Gfx::Color::from_bgra(light);
    auto dark_color = Gfx::Color::from_bgra(dark);
    if (light_color == s_light_selection_color && dark_color == s_dark_selection_color)
        return succeed();
    s_light_selection_color = light_color;
    s_dark_selection_color = dark_color;
    auto theme = load_page_theme();
    if (theme.is_error())
        return fail("could not load Ladybird's Default.ini theme");
    for (auto* handle : bridge->views)
        handle->view->update_system_theme(theme.value());
    return succeed();
}

extern "C" int32_t elaris_ladybird_pump(ElarisLadybird* bridge) {
    if (!bridge || !s_application)
        return fail("Ladybird is not initialized");
    if (!on_owner_thread(bridge))
        return fail("event loop must be pumped on the initialization thread");
    s_event_loop->pump(Core::EventLoop::WaitMode::PollForEvents);
    sync_playback(*bridge);
    discard_stale_permissions(*bridge);
    return succeed();
}

extern "C" int32_t elaris_ladybird_wait(ElarisLadybird* bridge, int32_t timeout_us) {
    if (!bridge || !s_application)
        return fail("Ladybird is not initialized");
    if (!on_owner_thread(bridge))
        return fail("event loop must be pumped on the initialization thread");
    // A timer bounds the blocking pump, so it returns by the timeout even with nothing else to do.
    RefPtr<Core::Timer> timer;
    if (timeout_us >= 0) {
        timer = Core::Timer::create_single_shot(AK::Duration::from_microseconds(timeout_us), [] {});
        timer->start();
    }
    s_event_loop->pump(Core::EventLoop::WaitMode::WaitForEvents);
    sync_playback(*bridge);
    discard_stale_permissions(*bridge);
    if (timer)
        timer->stop();
    return succeed();
}

struct ElarisLadybirdWaker {
    NonnullRefPtr<Core::WeakEventLoopReference> event_loop;
};

extern "C" ElarisLadybirdWaker* elaris_ladybird_create_waker(ElarisLadybird* bridge) {
    if (!bridge || !s_application || !on_owner_thread(bridge)) {
        fail("a waker must be created on the initialization thread");
        return nullptr;
    }
    return new ElarisLadybirdWaker{Core::EventLoop::current_weak()};
}

extern "C" void elaris_ladybird_wake(ElarisLadybirdWaker* waker) {
    if (!waker)
        return;
    // The weak reference is revoked when the event loop goes, so this is safe from any thread at any time.
    if (auto event_loop = waker->event_loop->take(); event_loop.is_alive())
        event_loop->wake();
}

extern "C" void elaris_ladybird_destroy_waker(ElarisLadybirdWaker* waker) {
    delete waker;
}

extern "C" void elaris_ladybird_destroy_view(ElarisLadybirdView* handle) {
    if (!handle)
        return;
    if (!on_owner_thread(handle->bridge)) {
        fail("view destruction must run on the initialization thread");
        return;
    }
    end_element_preview(handle);
    cancel_element_pick(handle);
    if (handle->extension_owner.has_value())
        s_application->close_extension_popup(*handle->extension_owner);
    if (handle->view->extension_sidebar_window().has_value() && !handle->sidebar_closing) {
        handle->sidebar_closing = true;
        s_application->close_extension_sidebar_view(handle->view->view_id());
    }
    s_application->close_extension_popup(handle->view->view_id());

    // The host has already committed to removing this view. Keep its page alive just long
    // enough to run Ladybird's close path without raising a dialog for a removed tab.
    cancel_authentication(*handle);
    handle->passkeys->abandon();
    cancel_permissions(*handle);
    cancel_external_url(*handle);
    if (handle->bridge->focused_view == handle)
        handle->bridge->focused_view = nullptr;
    if (handle->bridge->last_active_extension_view == handle)
        handle->bridge->last_active_extension_view = nullptr;
    auto& views = handle->bridge->views;
    auto pending_child = [&] {
        return std::find_if(views.begin(), views.end(), [handle](auto const* view) {
            return view->popup_source == handle || view->sidebar_source == handle;
        });
    };
    while (auto* child = [&]() -> ElarisLadybirdView* {
        auto it = pending_child();
        return it == views.end() ? nullptr : *it;
    }())
        elaris_ladybird_destroy_view(child);
    auto close = handle->popup_closed ? AK::Function<void()>{} : handle->view->prepare_for_close_without_prompting();
    views.erase(std::remove(views.begin(), views.end(), handle), views.end());
    if (handle->extension_prompt) {
        if (handle->extension_prompt == ELARIS_EXTENSION_PERMISSION)
            s_application->answer_extension_permission_prompt(handle->extension_request, false);
        s_application->show_next_extension_prompt();
    }
    update_now_playing(*handle->bridge);
    delete handle;
    if (close)
        close();
}

extern "C" void elaris_ladybird_destroy(ElarisLadybird* bridge) {
    if (!bridge)
        return;
    if (!on_owner_thread(bridge)) {
        fail("shutdown must run on the initialization thread");
        return;
    }
    if (s_application->reports_extension_windows)
        WebView::ExtensionTabs::set_ui_window_request_handler({});
    (void)elaris_ladybird_suspend_downloads(bridge);
    s_application->set_media_session_platform_backend(nullptr);
    bridge->download_observer.reset();
#if defined(AK_OS_MACOS)
    // Commands and windows must stop before the views they use are destroyed.
    if (bridge->media_link)
        bridge->media_link->live = false;
    bridge->media_controls = nullptr;
#endif
    // Picture-in-Picture windows own views of this bridge, so they close before the other views do.
    WebView::PictureInPictureManager::the().destroy_all_windows();
    s_application->clear_extension_prompts();
    while (!bridge->views.empty())
        elaris_ladybird_destroy_view(bridge->views.back());
    while (!s_discarded_tabs.empty())
        elaris_ladybird_forget_discarded(s_discarded_tabs.begin()->first);
    for (auto const& item : bridge->sessions) {
        auto& downloader = item.second->file_downloader();
        downloader.cancel_unresumable_downloads();
        downloader.pause_active_downloads();
        WebView::Application::request_server_manager().retire_session(*item.second);
        item.second->cookie_jar = WebView::CookieJar::create();
    }
    (void)close_private_downloads(*bridge);
    WebView::Application::default_session().cookie_jar = WebView::CookieJar::create();
    s_application->host = nullptr;
    delete bridge;
    s_application = nullptr;
    s_download_directory_override.clear();
}

extern "C" char const* elaris_ladybird_last_error(void) {
    return s_last_error.c_str();
}
