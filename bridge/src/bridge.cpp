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
#include <LibWebView/CookieJar.h>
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
#include <LibWebView/BrowsingSession.h>
#include <LibWebView/CanonicalDocument.h>
#include <LibWebView/CanonicalTraversable.h>
#include <LibWebView/ContextMenuRequest.h>
#include <LibWebView/Extension.h>
#include <LibWebView/ExtensionActions.h>
#include <LibWebView/ExtensionMenus.h>
#include <LibWebView/ExtensionPopup.h>
#include <LibWebView/ExtensionRegistry.h>
#include <LibWebView/ExtensionToolbarIcons.h>
#include <LibWebView/FileDownloader.h>
#include <LibWebView/HeadlessWebView.h>
#include <LibWebView/NowPlayingInfo.h>
#include <LibWebView/PageBackingStores.h>
#include <LibWebView/PageTranslation.h>
#include <LibWebView/PermissionManager.h>
#include <LibWebView/ProcessManager.h>
#include <LibWebView/ProcessSnapshot.h>
#include <LibWebView/SessionHistory.h>
#include <LibWebView/Settings.h>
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

// An opt-in location source for the loopback permission smoke page.
class TestLocationProvider final : public Core::GeolocationProvider {
    AK_ALLOC_WITH_KMALLOC;

  public:
    ErrorOr<RequestId, Core::GeolocationError> request_current_position(SuccessCallback success,
                                                                        ErrorCallback) override {
        auto id = ++m_next_id;
        auto timer = Core::Timer::create_single_shot(AK::Duration::from_milliseconds(1),
                                                     [this, id, success = AK::move(success)] {
                                                         auto timer = m_pending.extract(id);
                                                         success({51.5, -0.12, 100.0, {}, {}, {}, {}});
                                                     });
        timer->start();
        m_pending.emplace(id, AK::move(timer));
        return id;
    }

    void cancel_current_position_request(RequestId id) override {
        m_pending.erase(id);
    }

    ErrorOr<WatchId, Core::GeolocationError> start_watching_position(SuccessCallback success,
                                                                     ErrorCallback error) override {
        return request_current_position(AK::move(success), AK::move(error));
    }

    void stop_watching_position(WatchId id) override {
        cancel_current_position_request(id);
    }
    Core::GeolocationAuthorization authorization() const override {
        return Core::GeolocationAuthorization::Authorized;
    }

  private:
    RequestId m_next_id{};
    std::map<RequestId, NonnullRefPtr<Core::Timer>> m_pending;
};

// The development and test switches the host set, if any. The bridge reads no environment variables itself.
static uint32_t s_dev_options = 0;

class DevelopmentCaptureAuthorizer final : public WebView::CaptureAuthorizer {
  public:
    explicit DevelopmentCaptureAuthorizer(AK::NonnullOwnPtr<WebView::CaptureAuthorizer> authorizer)
        : m_authorizer(AK::move(authorizer)) {}

    WebView::CaptureAuthorization authorization(WebView::CaptureDevice device) const override {
        if (device == WebView::CaptureDevice::Microphone)
            return WebView::CaptureAuthorization::Denied;
        return m_authorizer->authorization(device);
    }

    void request_authorization(WebView::CaptureDevice device,
                               AK::Function<void(WebView::CaptureAuthorization)> on_complete) override {
        if (device == WebView::CaptureDevice::Microphone) {
            on_complete(WebView::CaptureAuthorization::Denied);
            return;
        }
        m_authorizer->request_authorization(device, AK::move(on_complete));
    }

    void open_system_settings(WebView::CaptureDevice device) override {
        m_authorizer->open_system_settings(device);
    }

  private:
    AK::NonnullOwnPtr<WebView::CaptureAuthorizer> m_authorizer;
};

#if defined(AK_OS_LINUX)
// Whether the host asked for frames in GPU memory (elaris_ladybird_request_gpu_frames).
static bool s_gpu_frames_requested = false;
#if defined(USE_VULKAN_DMABUF_IMAGES)
static Optional<Gfx::GpuDeviceIdentity> s_presentation_gpu;
#endif
static Vector<u64> s_presentation_modifiers;

// Whether the host asked for frames in GPU memory.
static bool gpu_frames_requested() {
    return s_gpu_frames_requested || (s_dev_options & ELARIS_LADYBIRD_DEV_GPU_FRAMES) != 0;
}
#endif

class ElarisApplication final : public WebView::Application {
    WEB_VIEW_APPLICATION(ElarisApplication)

  public:
    ElarisLadybird* host{};
    void extensions_did_change() override;
    void show_extension_install_prompt(WebView::ExtensionInstallPrompt const&) override;
    void show_extension_permission_prompt(WebView::ExtensionPermissionPrompt const&) override;
    void close_extension_permission_prompt(u64) override;
    void show_extension_notice(String const&, String const&) override;
    AK::OwnPtr<WebView::ExtensionPopup> create_extension_popup(WebView::ViewImplementation&, String) override;
    WebView::ExtensionToolbarIcons extension_icons{[this] { extensions_did_change(); }};
    void publish_extension_icons();
    Vector<u64> published_icons;
    ElarisLadybirdView* extension_target() const;
    struct PendingExtensionPrompt {
        ElarisExtensionPrompt kind;
        u64 request;
        String message;
    };
    std::deque<PendingExtensionPrompt> extension_prompts;
    void show_next_extension_prompt();
    void clear_extension_prompts();
    // What the extensions page is told of a call it made: an install to answer, or a notice. Set only while that
    // call runs, as the prompts it raises come before it returns.
    struct ManagerPrompt {
        bool install{};
        u64 request{};
        String message;
        bool active{};
    };
    ManagerPrompt* manager_prompt{};
    void prompt_extension(ElarisExtensionPrompt kind, u64 request, String const& message);
    void send_extensions(ElarisLadybirdView&);
    struct CachedPermissions {
        String version;
        bool update_pending;
        Optional<Vector<WebView::ExtensionPermissionGroup>> groups;
    };
    AK::HashMap<String, CachedPermissions> permission_cache;
    AK::JsonArray installed_extensions_json();

    explicit ElarisApplication(Optional<AK::ByteString> helper_directory = {})
        : WebView::Application(AK::move(helper_directory)) {
#if defined(AK_OS_MACOS)
        set_spell_checker(Elaris::make_spell_checker_macos());
#endif
    }
    // Elaris has its own privacy settings UI, so use the same user-initiated fetch path as Ladybird's
    // settings page when a filter list is enabled. Automatic updates may be disabled independently.
    void request_content_blocker_list_download(AK::StringView identifier) {
        WebView::Application::download_content_blocker_list_if_needed(AK::Badge<ElarisApplication>{}, identifier);
    }
    // Ladybird opens a page's highlighted source in a blank tab. Elaris adopts it like a popup.
    Optional<WebView::ViewImplementation&>
    open_blank_new_tab(Web::HTML::ActivateTab, WebView::ViewImplementation const*, MayBePrivate) const override;

    // The host process is Elaris, not a Ladybird browser, so its own crashes are never captured or reported.
    bool captures_browser_crashes() const override {
        return false;
    }
    NonnullOwnPtr<WebView::NotificationBackend> create_notification_backend() override {
#if defined(AK_OS_MACOS)
        return Elaris::make_notification_backend_macos();
#elif defined(AK_OS_LINUX)
        return make<WebView::NotificationBackendFreedesktop>();
#else
        return WebView::Application::create_notification_backend();
#endif
    }

    NonnullOwnPtr<WebView::CaptureAuthorizer> create_capture_authorizer() override {
#if defined(AK_OS_MACOS)
        NonnullOwnPtr<WebView::CaptureAuthorizer> authorizer = make<Ladybird::CaptureAuthorizerMacOS>();
#else
        NonnullOwnPtr<WebView::CaptureAuthorizer> authorizer = WebView::Application::create_capture_authorizer();
#endif
        if (s_dev_options & ELARIS_LADYBIRD_DEV_MICROPHONE_DENIED)
            return make<DevelopmentCaptureAuthorizer>(AK::move(authorizer));
        return authorizer;
    }

    ErrorOr<AK::LexicalPath> default_path_for_downloaded_file(AK::ByteString const& file) const override;
    // Elaris chooses download paths itself, so Ladybird only asks here for a screenshot, which goes to the download
    // directory.
    NonnullRefPtr<Core::Promise<AK::ByteString>> ask_user_for_download_path(AK::ByteString const& file) const override {
        if (!saving_screenshot)
            return WebView::Application::ask_user_for_download_path(file);
        auto path = default_path_for_downloaded_file(file);
        if (path.is_error())
            return Core::Promise<AK::ByteString>::rejected(path.release_error());
        return Core::Promise<AK::ByteString>::resolved(path.value().string());
    }
    // Set while a screenshot is being saved.
    bool saving_screenshot{false};
#if defined(AK_OS_MACOS) || defined(AK_OS_LINUX)
    void resolve_external_url_handler(URL::URL const& url,
                                      WebView::ExternalURLHandlerCallback callback) const override {
        Elaris::resolve_external_url_handler(url, AK::move(callback));
    }
#endif
    void display_error_dialog(AK::StringView message) const override;

    bool supports_picture_in_picture() const override {
#if defined(AK_OS_MACOS)
        return true;
#else
        return false;
#endif
    }
    AK::OwnPtr<WebView::PictureInPictureWindow>
    create_picture_in_picture_window(WebView::WebContentPage& requesting_page,
                                     WebView::CanonicalTraversable& traversable, Gfx::IntSize video_size) override;

  private:
    void open_navigation_in_new_tab(Web::HTML::PreparedNavigationDescriptor, Web::HTML::ActivateTab,
                                    WebView::ViewImplementation const*) const override;
    Core::EventLoop& create_platform_event_loop() override;

    bool should_coordinate_browser_process() const override {
        return false;
    }

    // Pulling past a scroller's edge and springing back needs to know when the fingers lift, which the host reports
    // with each scroll's gesture phase. Hosts report it from macOS touchpads.
    bool platform_scrolls_elastically() const override {
#if defined(AK_OS_MACOS)
        return true;
#else
        return false;
#endif
    }

    // Only macOS sends the momentum scroll events that keep a flick gliding after the fingers lift. Elsewhere the
    // Compositor synthesizes that momentum itself.
    bool platform_reports_scroll_momentum() const override {
#if defined(AK_OS_MACOS)
        return true;
#else
        return false;
#endif
    }

#if defined(AK_OS_LINUX)
    // Prefer layouts advertised by Wayland. Without feedback keep the linear layout Rune can import.
    Vector<u64> platform_presentation_drm_format_modifiers() const override {
        if (!gpu_frames_requested())
            return {};
        if (!s_presentation_modifiers.is_empty())
            return s_presentation_modifiers;
        return {0 /* DRM_FORMAT_MOD_LINEAR */};
    }

#if defined(USE_VULKAN_DMABUF_IMAGES)
    // The Compositor paints on the GPU the window system presents on, as in Ladybird's own Linux UI, so the frames it
    // shares need no copy from another GPU.
    Optional<Gfx::GpuDeviceIdentity> platform_presentation_gpu_device() const override {
        return s_presentation_gpu;
    }
#endif
#endif
};

#if defined(AK_OS_MACOS)
// Work that another thread hands to the owner thread. The owner clears `live` before it tears down what the work uses,
// so work that runs later does nothing.
struct OwnerLink {
    NonnullRefPtr<Core::WeakEventLoopReference> loop = Core::EventLoop::current_weak();
    bool live{true};
};

static void post_to_owner(std::shared_ptr<OwnerLink> const& link, AK::Function<void()> work) {
    auto owner = link->loop->take();
    if (!owner)
        return;
    owner->deferred_invoke([link, work = AK::move(work)] {
        if (link->live)
            work();
    });
    owner->wake();
}
#endif

// A headless view whose frames the host reads from CPU memory, as Ladybird's TerminalWebView does.
class ElarisWebView final : public WebView::HeadlessWebView {
  public:
    static AK::ErrorOr<AK::NonnullOwnPtr<ElarisWebView>> create(Core::AnonymousBuffer theme, Web::DevicePixelSize size,
                                                                WebView::BrowsingSession& session,
                                                                WebView::CanonicalTraversable* popup,
                                                                WebView::ViewImplementation* owner) {
        auto view = AK::adopt_own(*new ElarisWebView(AK::move(theme), size, session));
        if (owner) {
            view->m_is_extension_popup = true;
            view->set_owner_view(*owner);
        }
        if (popup)
            TRY(view->initialize_tab(Web::HTML::VisibilityState::Visible, *popup));
        else
            TRY(view->initialize_tab(Web::HTML::VisibilityState::Visible));
        view->set_presents_from_cpu_memory(true);
        return view;
    }

    using WebView::ViewImplementation::browser_ui_load_url;

    void set_viewport(Web::DevicePixelSize size, double device_pixel_ratio) {
        m_device_pixel_ratio = device_pixel_ratio;
        reset_viewport_size(size);
    }

#if defined(AK_OS_MACOS)
    ~ElarisWebView() override {
        m_resize_link->live = false;
    }

    void resize_hosted_view(u64 id, int width, int height, double scale) {
        auto token = Elaris::claim_resize(id, width, height, [link = m_resize_link, this](uint64_t token) {
            post_to_owner(link, [this, token] { commit_synchronized_resize(token); });
        });
        if (token)
            begin_synchronized_resize(token);
        set_viewport({width, height}, scale);
        if (token)
            await_synchronized_resize_frame(token, {width, height});
    }

    void did_hold_synchronized_resize_frame(u64 token) override {
        Elaris::resize_frame_held(token);
    }
    void did_commit_synchronized_resize(u64 token) override {
        Elaris::resize_committed(token);
    }
#endif

    Gfx::IntRect damage() const {
        return m_damage;
    }
    void clear_damage() {
        m_damage = {};
    }
    uint64_t serial() const {
        return m_serial;
    }

#if defined(AK_OS_LINUX)
    // Presents frames in dmabufs for the host's GPU to read in place. The Compositor may paint into a backing store
    // again only once the host has read the frame in it, which the host reports.
    bool set_gpu_frames(bool enabled) {
        // Switching to bitmaps does not release GPU buffers still in use by either renderer.
        // Keep tracking releases once GPU presentation has ever been enabled for this view.
        m_gpu_frames |= enabled;
        set_presents_from_cpu_memory(!enabled);
        return true;
    }
    bool gpu_frames() const {
        return m_gpu_frames;
    }

    // Lets the Compositor paint into the backing stores of frames up to `read_serial` again.
    void release_read(uint64_t read_serial) {
        m_read_serial = std::max(m_read_serial, read_serial);
        auto const done = [&](auto const& held) { return held.frame_serial <= m_read_serial; };
        for (auto const& held : m_held_stores) {
            if (done(held))
                ViewImplementation::release_backing_store(held.bitmap_id);
        }
        std::erase_if(m_held_stores, done);
    }

    // A shrinking page keeps its two backing stores for seconds. The host holds on to a frame in one of them, so the
    // page could not paint its new layout. The exact size makes the Compositor allocate new ones. It does not while it
    // renders a frame, so ask again until a frame has the size.
    void fit_backing_stores() {
        WebView::Application::the().update_compositor_viewport(page().compositor_context_id(),
                                                               viewport_size().to_type<int>(), m_device_pixel_ratio);
    }

    // For a few frames after a resize the Compositor still gives frames the old size.
    bool shows_frame_of_its_size() {
        auto frame = backing_stores().displayed_frame();
        return frame.has_value() && frame->size == viewport_size().to_type<int>();
    }

    // The host reads the displayed frame from its backing store from now on.
    void did_take_frame(i32 bitmap_id) {
        m_store_serials[bitmap_id] = m_serial;
    }

    uint64_t frame_serial_of_store(i32 bitmap_id) const {
        auto it = m_store_serials.find(bitmap_id);
        return it == m_store_serials.end() ? 0 : it->second;
    }
#endif
#if defined(AK_OS_MACOS)
    // Shows frames to the host as GPU surfaces: each is copied on the GPU into a surface of the blitter's, which the
    // host samples in place. The backing stores themselves are released as they would be for CPU reads.
    bool set_gpu_frames(bool enabled) {
        // The copy reads each frame on the GPU, after the Compositor's work to draw it, so the Compositor hands a frame
        // over once that work is scheduled rather than polling until it is done.
        set_presents_from_cpu_memory(!enabled);
        if (!enabled) {
            m_blitter.reset();
            return true;
        }
        if (!m_blitter)
            m_blitter = Elaris::FrameBlitter::create();
        return m_blitter != nullptr;
    }
    Elaris::FrameBlitter* blitter() const {
        return m_blitter.get();
    }
    // Each copy surface is as large as the page, so once the page stops painting only the one on screen is kept.
    void did_copy_frame() {
        if (!m_trim_timer) {
            m_trim_timer = Core::Timer::create_single_shot(BLITTER_IDLE_TRIM, [this] {
                if (m_blitter)
                    m_blitter->trim();
            });
        }
        m_trim_timer->restart();
    }
    bool gpu_frames() const {
        return m_blitter != nullptr;
    }
#endif

    // Called when whether the view can go back or forward changes.
    AK::Function<void()> on_navigation_state_change;
    AK::Function<void(WebView::ContextMenuRequest)> on_menu;
    AK::Function<void(ByteString const&, bool)> on_copy;
    AK::Function<void(Web::HTML::PreparedNavigationDescriptor, Web::HTML::ActivateTab)> on_open_tab;
    // Called on the owner thread each time the view presents a frame.
    AK::Function<void()> on_presented;
    // The Compositor's CoreAnimation context showing the view's frames, or 0 for none.
    AK::Function<void(u64)> on_remote_layer;

    void set_owner(WebView::ViewImplementation& owner) {
        set_owner_view(owner);
    }

    // Force dark for this view's pages, in place of Ladybird's process-wide setting. A private view always has
    // one; a view of another profile's session has one once its host has chosen.
    void set_force_dark_settings(bool enabled, AK::HashMap<AK::String, bool> overrides) {
        m_force_dark_chosen = true;
        m_force_dark_enabled = enabled;
        m_force_dark_overrides = AK::move(overrides);
        page().async_set_force_dark_settings(m_force_dark_enabled, m_force_dark_overrides);
    }

    bool force_dark_enabled() const {
        return m_force_dark_enabled;
    }
    size_t force_dark_override_count() const {
        return m_force_dark_overrides.size();
    }

    void set_private_force_dark_settings(bool enabled, AK::HashMap<AK::String, bool> overrides) {
        if (is_private() != WebView::IsPrivate::Yes)
            return;
        set_force_dark_settings(enabled, AK::move(overrides));
    }

    // A page that starts after the display is set paces its frames to it, as Ladybird's Hub view does.
    void prepare_page_for_navigable(WebView::WebContentPage& page) override {
        HeadlessWebView::prepare_page_for_navigable(page);
        update_compositor_display_metadata(page);
        if (is_private() == WebView::IsPrivate::Yes || m_force_dark_chosen)
            page.async_set_force_dark_settings(m_force_dark_enabled, m_force_dark_overrides);
    }

    void insert_clipboard_item(Web::Clipboard::SystemClipboardItem item) override {
        auto& page = focused_navigable_host();
        auto extension = page.client().hosted_extension();
        bool activated = traversable().has_system_focus() && page.has_transient_user_activation();
        bool extension_copy =
            activated && extension && is_clipboard_data_written_by(item, extension->base_url().origin());
        // A site's Copy button uses the Clipboard API outside a browser edit command.
        // Never let an extension fall back to a non-sensitive page copy.
        bool page_copy = activated && !extension && is_clipboard_data_written_by(item, permission_origin());
        if (on_copy && (extension_copy || page_copy || is_running_clipboard_command_on(page))) {
            for (auto const& representation : item.system_clipboard_representations) {
                if (representation.name != "text/plain"sv)
                    continue;
                if (auto const* text = representation.data.get_pointer<ByteString>(); text && !text->is_empty())
                    on_copy(*text, extension_copy);
                break;
            }
        }
        HeadlessWebView::insert_clipboard_item(AK::move(item));
    }

    void did_request_context_menu(WebView::ContextMenuRequest request) override {
        if (on_menu)
            on_menu(AK::move(request));
    }

    WebView::ViewImplementation* create_view_for_new_tab_or_window(WebView::IsPrivate) override {
        return nullptr;
    }

    // Elaris decides which tabs sleep; Ladybird saves and restores what they hold.
    Function<void()> on_discard_requested;

  private:
#if defined(AK_OS_MACOS)
    std::shared_ptr<OwnerLink> m_resize_link = std::make_shared<OwnerLink>();
#endif
    bool m_force_dark_chosen{};
    bool m_force_dark_enabled{};
    AK::HashMap<AK::String, bool> m_force_dark_overrides;

    void did_change_state() override {
        if (on_navigation_state_change)
            on_navigation_state_change();
    }

    bool supports_discarding() const override {
        return true;
    }

    void did_request_discard() override {
        if (on_discard_requested)
            on_discard_requested();
    }

    ElarisWebView(Core::AnonymousBuffer theme, Web::DevicePixelSize size, WebView::BrowsingSession& session)
        : HeadlessWebView(AK::move(theme), size, session) {}

#if defined(AK_OS_LINUX)
    void release_backing_store(i32 bitmap_id) override {
        // A replaced backing store is free once the host read the frame it took from it. A frame the host took and
        // never drew is covered by the next one it read.
        auto frame_serial = frame_serial_of_store(bitmap_id);
        m_store_serials.erase(bitmap_id);
        if (m_gpu_frames && bitmap_id >= 0 && frame_serial > m_read_serial)
            m_held_stores.push_back({bitmap_id, frame_serial});
        else
            ViewImplementation::release_backing_store(bitmap_id);
    }
#endif

    void did_create_remote_layer(Compositing::RemoteLayerHostHandle handle) override {
        auto context_id = handle.kind == Compositing::RemoteLayerHostKind::CoreAnimationContext ? handle.id : 0;
        if (on_remote_layer)
            on_remote_layer(context_id);
    }

    // The frame is on screen already; the host only hears that there is a new one.
    void did_present_frame_in_remote_layer(Gfx::IntSize, double) override {
        ++m_serial;
        if (on_ready_to_paint)
            on_ready_to_paint();
    }

    void did_accept_presented_backing_store(i32 bitmap_id, Gfx::IntRect damage_rect) override {
        m_damage = m_damage.is_empty() ? damage_rect : m_damage.united(damage_rect);
        ++m_serial;
#if defined(AK_OS_LINUX)
        m_store_serials.erase(bitmap_id);
#else
        (void)bitmap_id;
#endif
        if (on_presented)
            on_presented();
    }

    Gfx::IntRect m_damage;
    uint64_t m_serial{};
#if defined(AK_OS_MACOS)
    // How long a page goes without a new frame before its spare copy surfaces are freed.
    static constexpr auto BLITTER_IDLE_TRIM = AK::Duration::from_seconds(5);
    std::unique_ptr<Elaris::FrameBlitter> m_blitter;
    RefPtr<Core::Timer> m_trim_timer;
#endif
#if defined(AK_OS_LINUX)
    struct HeldStore {
        i32 bitmap_id;
        uint64_t frame_serial;
    };
    bool m_gpu_frames{};
    uint64_t m_read_serial{};
    // The frame the host took from each backing store, and the stores waiting for the host to read theirs.
    std::map<i32, uint64_t> m_store_serials;
    std::vector<HeldStore> m_held_stores;
#endif
};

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

enum class FormPicker { None, File, Color, Date, Select };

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
    PendingPageDialog dialog{};
    bool extensions_dirty{};
    ElarisExtensionPrompt extension_prompt{};
    uint64_t extension_request{};
    uint64_t extension_token{};
    Optional<u64> extension_owner{};
    bool extension_ready{};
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
    std::deque<PendingPermission> permissions{};
    ElarisLadybirdView* popup_source{};
    uint64_t popup_request{};
    bool popup_closed{};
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

class ElarisDownloadObserver final : public WebView::FileDownloaderObserver {
  public:
    ElarisDownloadObserver(ElarisLadybird& bridge, WebView::FileDownloader& downloader, uint64_t session_id = 0)
        : FileDownloaderObserver(downloader), m_bridge(bridge), m_session_id(session_id) {
        // Ladybird restores the resumable downloads a previous run paused; report them so the
        // host lists them, paused, for the user to resume or cancel.
        for (auto const& download : downloader.downloads())
            emit_download(download);
    }

    void download_added(WebView::FileDownloader::Download const& download) override {
        emit_download(download, true);
    }
    void download_updated(WebView::FileDownloader::Download const& download) override {
        emit_download(download);
    }

  private:
    void emit_download(WebView::FileDownloader::Download const& download, bool added = false) {
        // Value 1 marks a private window's download, which only private windows list.
        if (!m_bridge.callback)
            return;
        auto url = to_utf8(download.url);
        auto path = download.destination.string();
        auto filename = AK::ByteString{download.destination.basename()};
        auto error = download.error.has_value() ? download.error->to_byte_string() : AK::ByteString{};
        ElarisLadybirdEvent event{};
        event.kind = ELARIS_LADYBIRD_DOWNLOAD;
        event.text = url.c_str();
        event.selection = filename.characters();
        event.destination = path.characters();
        event.error = error.is_empty() ? nullptr : error.characters();
        event.request_id = m_session_id;
        event.download_id = download.id;
        event.bytes_downloaded = download.downloaded_size;
        event.has_total_bytes = download.total_size.has_value();
        event.total_bytes = download.total_size.value_or(0);
        event.download_status = static_cast<ElarisLadybirdDownloadStatus>(static_cast<int>(download.status) + 1);
        // Bit 1: a private window's download. Bit 2: it can resume. Bit 4: it waits to retry.
        // Bit 8: the transfer was just added.
        event.value = (download.is_private == WebView::IsPrivate::Yes ? 1 : 0) | (download.can_resume ? 2 : 0) |
                      (download.is_waiting_to_retry ? 4 : 0) | (added ? 8 : 0);
        m_bridge.callback(m_bridge.context, &event);
    }

    ElarisLadybird& m_bridge;
    uint64_t m_session_id;
};

static bool download_path_is_available(AK::LexicalPath const& path) {
    if (FileSystem::exists(path.string()))
        return false;
    if (s_application->host) {
        for (auto const& entry : s_application->host->sessions) {
            for (auto const& download : entry.second->file_downloader().downloads()) {
                if (WebView::FileDownloader::status_is_active(download.status) &&
                    download.destination.string() == path.string())
                    return false;
            }
        }
    }
    for (auto const& download : WebView::Application::the().file_downloader().downloads()) {
        if (WebView::FileDownloader::status_is_active(download.status) &&
            download.destination.string() == path.string())
            return false;
    }
    return true;
}

static ErrorOr<AK::LexicalPath> unique_download_path(AK::ByteString const& directory, AK::String const& file) {
    if (!FileSystem::is_directory(directory))
        return Error::from_errno(ENOENT);

    auto destination = AK::LexicalPath::join(directory, file);
    if (download_path_is_available(destination))
        return destination;

    auto filename_bytes = file.to_byte_string();
    for (u64 index = 1;; ++index) {
        auto candidate_filename = Web::numbered_download_filename(filename_bytes, index);
        auto candidate = AK::LexicalPath::join(directory, candidate_filename.view());
        if (download_path_is_available(candidate))
            return candidate;
    }
}

ErrorOr<AK::LexicalPath> ElarisApplication::default_path_for_downloaded_file(AK::ByteString const& file) const {
    if (!s_download_directory_override.has_value())
        return WebView::Application::default_path_for_downloaded_file(file);
    return unique_download_path(*s_download_directory_override, Web::sanitize_suggested_download_filename(file));
}

Core::EventLoop& ElarisApplication::create_platform_event_loop() {
    if (s_event_loop)
        return *s_event_loop;
    return Core::EventLoop::initialize_for_current_thread();
}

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

// Elaris's own strings are English, so languages are named in English, as Ladybird's menu names them.
static String language_display_name(StringView language) {
    auto primary_language = WebView::primary_language_subtag(language);
    if (auto name = Unicode::language_display_name("en"sv, primary_language, Unicode::LanguageDisplay::Standard);
        name.has_value())
        return name->to_utf8();
    return MUST(String::from_utf8(primary_language));
}

// What the page menu offers to translate the page into, as {"offered","translated","items":[{"language","label",
// "checked","download","enabled"}]}. The items are worded as Ladybird's own translation menu words them.
static void emit_translation(ElarisLadybirdView& handle) {
    auto& translation = handle.view->page_translation();
    auto target_language = translation.target_language();
    JsonArray items;
    for (auto const& target : translation.target_languages()) {
        auto name = language_display_name(target.language);
        if (!target.needs_download) {
            JsonObject item;
            item.set("language"sv, target.language);
            item.set("label"sv, MUST(String::formatted("Translate to {}", name)));
            item.set("checked"sv,
                     target_language.has_value() && WebView::is_same_language(*target_language, target.language));
            item.set("download"sv, false);
            item.set("enabled"sv, true);
            MUST(items.append(move(item)));
        }
        if (!target.needs_download && !target.faster_after_download)
            continue;
        // "Download Dutch to Translate to English…" for a Dutch page, but "Download Italian to Translate…" for an
        // English one.
        String names = "Languages"_string;
        auto suffix = MUST(String::formatted(" to {}", name));
        if (!target.languages_to_download.is_empty()) {
            Vector<String> download_names;
            for (auto const& language : target.languages_to_download)
                download_names.append(language_display_name(language));
            names = MUST(String::join(" and "sv, download_names));
            if (any_of(target.languages_to_download,
                       [&](auto const& language) { return WebView::is_same_language(language, target.language); }))
                suffix = {};
        }
        auto verb = target.downloading ? "Downloading"sv : "Download"sv;
        auto purpose = target.needs_download ? "Translate"sv : "Faster Translation"sv;
        JsonObject item;
        item.set("language"sv, target.language);
        item.set("label"sv, MUST(String::formatted("{} {} for {}{}…", verb, names, purpose, suffix)));
        if (target.needs_download)
            item.set("label"sv, MUST(String::formatted("{} {} to Translate{}…", verb, names, suffix)));
        item.set("checked"sv, false);
        item.set("download"sv, true);
        item.set("enabled"sv, !target.downloading);
        MUST(items.append(move(item)));
    }
    JsonObject state;
    state.set("offered"sv, translation.is_offered());
    state.set("translated"sv, translation.is_translated());
    state.set("items"sv, move(items));
    auto json = state.serialized().to_byte_string();
    std::string text{json.characters(), json.length()};
    if (text == handle.translation_state)
        return;
    handle.translation_state = text;
    emit(&handle, ELARIS_LADYBIRD_TRANSLATION, text);
}

extern "C" int32_t elaris_ladybird_translate(ElarisLadybirdView* handle, char const* language, int32_t download) {
    if (!handle)
        return fail("view is required");
    if (!on_owner_thread(handle->bridge))
        return fail("translation must be asked for on the initialization thread");
    auto& translation = handle->view->page_translation();
    if (!language || !*language) {
        translation.show_original();
        return succeed();
    }
    auto target = String::from_utf8(StringView{language, strlen(language)});
    if (target.is_error())
        return fail("invalid language");
    if (download)
        translation.download_languages_for(target.release_value());
    else
        translation.translate_to(target.release_value());
    return succeed();
}

#if defined(AK_OS_LINUX)
static constexpr auto FULLSCREEN_LAYOUT_LIMIT = AK::Duration::from_milliseconds(2000);
static constexpr auto FULLSCREEN_SIZE_LIMIT = AK::Duration::from_milliseconds(80);
static constexpr auto FULLSCREEN_PROBE_INTERVAL = AK::Duration::from_milliseconds(16);
// A fast video can give two frames before the Compositor has the page's new drawing.
static constexpr auto FULLSCREEN_SHOW_DELAY = AK::Duration::from_milliseconds(48);
static constexpr auto FULLSCREEN_SHOW_LIMIT = AK::Duration::from_milliseconds(150);
static constexpr auto FULLSCREEN_SHOW_INTERVAL = AK::Duration::from_milliseconds(4);
static constexpr auto FULLSCREEN_QUICK_REPLY = AK::Duration::from_milliseconds(16);

static void report_fullscreen_laid_out(ElarisLadybirdView& handle) {
    auto wait = AK::move(handle.fullscreen_wait);
    wait->stop();
    emit(&handle, ELARIS_LADYBIRD_FULLSCREEN_LAID_OUT);
}

static void await_fullscreen_frames(ElarisLadybirdView* handle, NonnullRefPtr<Core::Timer> wait, bool still) {
    // A running animation can finish one old frame after layout. If nothing painted throughout
    // the resize, a still page may only produce the single frame we need.
    auto target = still ? handle->fullscreen_start_serial + 1 : handle->view->serial() + 2;
    handle->fullscreen_probe = Core::Timer::create_repeating(
        FULLSCREEN_SHOW_INTERVAL, [=, weak_view = handle->view->make_weak_ptr(), laid_out = MonotonicTime::now()] {
            if (!weak_view)
                return;
            if (handle->fullscreen_wait != wait) {
                handle->fullscreen_probe->stop();
                return;
            }
            auto waited = MonotonicTime::now() - laid_out;
            if (waited < FULLSCREEN_SHOW_DELAY || (handle->view->serial() < target && waited < FULLSCREEN_SHOW_LIMIT) ||
                !handle->view->shows_frame_of_its_size())
                return;
            handle->fullscreen_probe->stop();
            report_fullscreen_laid_out(*handle);
        });
    handle->fullscreen_probe->start();
}

enum class LastReply {
    None,
    Quick,
    Slow,
};

// Asks the page's main thread for a reply it can only give between tasks. The first one means the page has its new
// size. After that a slow one means the page has just laid out, and two quick ones a frame apart suggest it did so in
// between. Later tasks of a heavy page are not waited for. The page then still has to show a frame of its new size.
static void probe_fullscreen_layout(ElarisLadybirdView* handle, NonnullRefPtr<Core::Timer> wait, LastReply last) {
    auto weak_view = handle->view->make_weak_ptr();
    auto asked = MonotonicTime::now();
    handle->view->selected_text()->when_resolved([=](ByteString const&) {
        if (!weak_view || handle->fullscreen_wait != wait)
            return;
        auto now = MonotonicTime::now();
        auto reply = now - asked < FULLSCREEN_QUICK_REPLY ? LastReply::Quick : LastReply::Slow;
        auto serial = handle->view->serial();
        auto quick_pair = reply == LastReply::Quick && last == LastReply::Quick;
        auto sized = handle->view->shows_frame_of_its_size();
        if (!sized) {
            handle->view->fit_backing_stores();
        } else if (quick_pair && serial != handle->fullscreen_start_serial) {
            report_fullscreen_laid_out(*handle);
            return;
        }
        auto laid_out = (last != LastReply::None && reply == LastReply::Slow) || (quick_pair && sized);
        Core::EventLoop::current().deferred_invoke([=] {
            if (!weak_view || handle->fullscreen_wait != wait)
                return;
            if (laid_out) {
                await_fullscreen_frames(handle, wait, serial == handle->fullscreen_start_serial);
                return;
            }
            handle->fullscreen_probe = Core::Timer::create_single_shot(FULLSCREEN_PROBE_INTERVAL, [=] {
                if (weak_view && handle->fullscreen_wait == wait)
                    probe_fullscreen_layout(handle, wait, reply);
            });
            handle->fullscreen_probe->start();
        });
    });
}

// A heavy page can take half a second to lay out anew. The host shows the frame it has until then.
static void await_fullscreen_layout(ElarisLadybirdView& handle) {
    auto wait = Core::Timer::create_single_shot(FULLSCREEN_LAYOUT_LIMIT,
                                                [weak_view = handle.view->make_weak_ptr(), handle = &handle] {
                                                    if (weak_view)
                                                        report_fullscreen_laid_out(*handle);
                                                });
    handle.fullscreen_start_serial = handle.view->serial();
    handle.fullscreen_wait = wait;
    wait->start();
    probe_fullscreen_layout(&handle, wait, LastReply::None);
}

// The page waits for this before it changes anything, so with its new size it lays out once and not twice.
static void apply_web_fullscreen(ElarisLadybirdView& handle) {
    auto size_wait = AK::move(handle.fullscreen_size_wait);
    if (!size_wait)
        return;
    size_wait->stop();
    handle.view->set_is_fullscreen(handle.web_fullscreen ? Web::ViewportIsFullscreen::Yes
                                                         : Web::ViewportIsFullscreen::No);
    handle.view->fit_backing_stores();
    await_fullscreen_layout(handle);
}
#endif

static void set_web_fullscreen(ElarisLadybirdView& handle, bool fullscreen) {
    if (handle.web_fullscreen == fullscreen)
        return;
#if defined(AK_OS_LINUX)
    apply_web_fullscreen(handle);
    if (auto wait = AK::move(handle.fullscreen_wait))
        wait->stop();
    if (auto probe = AK::move(handle.fullscreen_probe))
        probe->stop();
#endif
    handle.web_fullscreen = fullscreen;
    // The host hears first, so it can hold on to the frame in the old layout.
    emit(&handle, ELARIS_LADYBIRD_WEB_FULLSCREEN, {}, fullscreen);
#if defined(AK_OS_LINUX)
    handle.fullscreen_size_wait = Core::Timer::create_single_shot(
        FULLSCREEN_SIZE_LIMIT, [weak_view = handle.view->make_weak_ptr(), handle = &handle] {
            if (weak_view)
                apply_web_fullscreen(*handle);
        });
    handle.fullscreen_size_wait->start();
#else
    handle.view->set_is_fullscreen(fullscreen ? Web::ViewportIsFullscreen::Yes : Web::ViewportIsFullscreen::No);
#endif
}

extern "C" int32_t elaris_ladybird_exit_web_fullscreen(ElarisLadybirdView* handle) {
    if (!handle || !on_owner_thread(handle->bridge))
        return fail("fullscreen exit requires the view owner thread");
    if (handle->web_fullscreen)
        handle->view->exit_fullscreen();
    return succeed();
}

static void emit_external_url(ElarisLadybirdView const& handle) {
    if (!handle.bridge->callback)
        return;
    auto const& pending = handle.external_url;
    ElarisLadybirdEvent event{};
    event.kind = ELARIS_LADYBIRD_EXTERNAL_URL;
    event.view_id = handle.id;
    event.request_id = pending.id;
    event.value = pending.kind;
    event.text = pending.url.c_str();
    event.destination = pending.origin.c_str();
    event.selection = pending.application.c_str();
    handle.bridge->callback(handle.bridge->context, &event);
}

static void show_external_url(ElarisLadybirdView& handle, int32_t kind, std::string url, std::string origin,
                              std::string application, AK::Function<void(bool)> reply) {
    if (auto previous = std::exchange(handle.external_url.reply, {}))
        previous(false);
    handle.external_url = {++handle.bridge->next_request, kind,           AK::move(url), AK::move(origin),
                           AK::move(application),         AK::move(reply)};
    emit_external_url(handle);
}

// A navigation, crash or close declines the open request and removes any notice.
static void cancel_external_url(ElarisLadybirdView& handle) {
    if (!handle.external_url.kind)
        return;
    auto reply = std::exchange(handle.external_url.reply, {});
    handle.external_url = {};
    if (reply)
        reply(false);
    emit_external_url(handle);
}

extern "C" int32_t elaris_ladybird_reply_to_external_url(ElarisLadybirdView* handle, uint64_t request_id,
                                                         int32_t open) {
    if (!handle || !on_owner_thread(handle->bridge))
        return fail("external link replies require the view owner thread");
    if (!request_id || handle->external_url.id != request_id)
        return succeed();
    auto reply = std::exchange(handle->external_url.reply, {});
    handle->external_url = {};
    emit_external_url(*handle);
    if (reply)
        reply(open == 1);
    return succeed();
}

extern "C" int32_t elaris_ladybird_reply_to_passkey(ElarisLadybirdView* handle, uint64_t request_id, int32_t choice) {
    if (!handle || !on_owner_thread(handle->bridge))
        return fail("passkey replies require the view owner thread");
    // A reply to a step that is gone, or of another kind, is stale: the ceremony has moved on.
    if (choice < 0)
        handle->passkeys->cancel(request_id);
    else
        handle->passkeys->choose(request_id, static_cast<size_t>(choice));
    return succeed();
}

extern "C" int32_t elaris_ladybird_reply_to_passkey_pin(ElarisLadybirdView* handle, uint64_t request_id,
                                                        char const* pin) {
    if (!handle || !on_owner_thread(handle->bridge))
        return fail("passkey replies require the view owner thread");
    if (!pin)
        handle->passkeys->cancel(request_id);
    else if (auto text = String::from_utf8(StringView{pin, strlen(pin)}); !text.is_error())
        handle->passkeys->submit_pin(request_id, text.release_value());
    else
        handle->passkeys->cancel(request_id);
    return succeed();
}

static AK::JsonObject accessibility_node_json(WebView::AccessibilityNodeData const& node,
                                              Gfx::IntRect const& bounds_in_viewport) {
    using Node = WebView::AccessibilityNodeData;
    AK::JsonObject object;
    object.set("id"sv, node.id);
    AK::JsonArray children;
    for (auto child : node.child_ids)
        children.must_append(child);
    object.set("children"sv, move(children));
    object.set("role"sv, MUST(String::from_utf16_with_replacement_character(node.role)));
    object.set("name"sv, node.name);
    auto const& details = *node.details;
    object.set("description"sv, details.description);
    object.set("value"sv, details.value);
    object.set("url"sv, details.url);
    AK::JsonArray bounds;
    for (auto value :
         {bounds_in_viewport.x(), bounds_in_viewport.y(), bounds_in_viewport.width(), bounds_in_viewport.height()})
        bounds.must_append(value);
    object.set("bounds"sv, move(bounds));
    object.set("focused"sv, node.is_focused);
    object.set("disabled"sv, node.is_disabled);
    object.set("heading_level"sv, node.heading_level);
    object.set("level"sv, node.hierarchical_level);
    object.set("live"sv, details.live);
    object.set("selected"sv, node.is_selected);
    object.set("checked"sv, static_cast<u8>(node.checked_state));
    object.set("expanded"sv, static_cast<u8>(node.expanded_state));
    object.set("pressed"sv, node.pressed_state == Node::PressedState::Pressed);
    object.set("editable"sv, node.is_editable);
    object.set("multiline"sv, node.is_multi_line);
    object.set("password"sv, node.is_password);
    object.set("read_only"sv, node.is_read_only);
    object.set("required"sv, node.is_required);
    object.set("invalid"sv, node.is_invalid);
    if (details.value_numeric.has_value())
        object.set("value_numeric"sv, *details.value_numeric);
    if (details.value_minimum.has_value())
        object.set("value_minimum"sv, *details.value_minimum);
    if (details.value_maximum.has_value())
        object.set("value_maximum"sv, *details.value_maximum);
    if (details.value_step.has_value())
        object.set("value_step"sv, *details.value_step);
    object.set("selection_start"sv, node.selection_start);
    object.set("selection_end"sv, node.selection_end);
    object.set("caret"sv, node.caret_offset);
    // The rest are left out at their defaults, which most nodes hold, so a large page's payload stays small.
    if (!details.language.is_empty())
        object.set("language"sv, details.language);
    if (!details.keybinding.is_empty())
        object.set("keybinding"sv, details.keybinding);
    if (node.is_multi_selectable)
        object.set("multi_selectable"sv, true);
    if (node.is_visited)
        object.set("visited"sv, true);
    if (details.column_span != 1)
        object.set("column_span"sv, details.column_span);
    if (details.row_span != 1)
        object.set("row_span"sv, details.row_span);
    if (details.cell_column_index >= 0)
        object.set("cell_column"sv, details.cell_column_index);
    if (details.table_row_index >= 0)
        object.set("table_row"sv, details.table_row_index);
    if (details.table_row_count >= 0)
        object.set("table_rows"sv, details.table_row_count);
    if (details.table_column_count >= 0)
        object.set("table_columns"sv, details.table_column_count);
    return object;
}

static void emit_accessibility(ElarisLadybirdView const& handle, int32_t kind, AK::JsonObject const& payload) {
    if (!handle.accessibility || !handle.id)
        return;
    auto json = payload.serialized().to_byte_string();
    emit(&handle, ELARIS_LADYBIRD_ACCESSIBILITY, std::string{json.characters(), json.length()}, kind);
}

// Adds a node and every node under it, since a node that moves takes its descendants' viewport bounds along.
static void append_accessibility_subtree(ElarisLadybirdView const& handle, i64 id, AK::HashTable<i64>& seen,
                                         AK::JsonArray& array) {
    auto const* node = handle.accessibility_tree.node(id);
    if (!node || seen.set(id) != AK::HashSetResult::InsertedNewEntry)
        return;
    array.must_append(accessibility_node_json(*node, handle.accessibility_tree.bounds_in_viewport(*node)));
    for (auto child : node->child_ids)
        append_accessibility_subtree(handle, child, seen, array);
}

static void request_whole_accessibility_tree(ElarisLadybirdView& handle) {
    handle.accessibility_whole_tree_pending = true;
    handle.view->request_accessibility_tree();
}

static void install_accessibility(ElarisLadybirdView& handle) {
    handle.view->on_accessibility_tree_received = [&handle](u64 sequence, auto const& tree) {
        if (!handle.accessibility)
            return;
        auto nodes = tree.decode();
        if (nodes.is_error())
            return;
        handle.accessibility_whole_tree_pending = false;
        handle.accessibility_tree.update_tree(nodes.release_value(), sequence);
        AK::JsonObject payload;
        payload.set("seq"sv, sequence);
        AK::JsonArray array;
        AK::HashTable<i64> seen;
        append_accessibility_subtree(handle, handle.accessibility_tree.root_id(), seen, array);
        payload.set("nodes"sv, move(array));
        emit_accessibility(handle, 1, payload);
    };
    handle.view->on_accessibility_tree_changed = [&handle](u64 base, u64 sequence, auto const& encoded_delta) {
        // Every change before the whole tree arrives is to a tree this view no longer holds.
        if (!handle.accessibility || handle.accessibility_whole_tree_pending)
            return;
        auto delta = encoded_delta.decode();
        auto removed_ids = delta.is_error() ? AK::Optional<AK::Vector<i64>>{}
                                            : handle.accessibility_tree.apply_delta(delta.value(), base, sequence);
        if (!removed_ids.has_value()) {
            request_whole_accessibility_tree(handle);
            return;
        }
        AK::JsonObject payload;
        payload.set("base"sv, base);
        payload.set("seq"sv, sequence);
        AK::JsonArray array;
        AK::HashTable<i64> seen;
        for (auto const& node : delta.value().changed_nodes)
            append_accessibility_subtree(handle, node.id, seen, array);
        payload.set("nodes"sv, move(array));
        AK::JsonArray removed;
        for (auto id : *removed_ids)
            removed.must_append(id);
        payload.set("removed"sv, move(removed));
        emit_accessibility(handle, 2, payload);
    };
    handle.view->on_accessibility_focus_changed = [&handle](i64 node) {
        AK::JsonObject payload;
        payload.set("focus"sv, node);
        emit_accessibility(handle, 3, payload);
    };
}

extern "C" int32_t elaris_ladybird_set_accessibility(ElarisLadybirdView* handle, int32_t enabled) {
    if (!handle || !on_owner_thread(handle->bridge))
        return fail("accessibility requires the view owner thread");
    handle->accessibility = enabled != 0;
    if (handle->accessibility) {
        request_whole_accessibility_tree(*handle);
    } else {
        handle->accessibility_tree = {};
        handle->accessibility_whole_tree_pending = false;
    }
    return succeed();
}

extern "C" int32_t elaris_ladybird_accessibility_action(ElarisLadybirdView* handle, int64_t node, char const* action) {
    if (!handle || !on_owner_thread(handle->bridge) || !action)
        return fail("invalid accessibility action");
    auto name = AK::StringView{action, strlen(action)};
    if (!name.is_one_of("press"sv, "focus"sv, "scroll_into_view"sv))
        return fail("unknown accessibility action");
    handle->view->perform_accessibility_action(node, MUST(String::from_utf8(name)));
    return succeed();
}

extern "C" int32_t elaris_ladybird_accessibility_set_value(ElarisLadybirdView* handle, int64_t node, double value) {
    if (!handle || !on_owner_thread(handle->bridge) || !std::isfinite(value))
        return fail("invalid accessibility value");
    handle->view->perform_accessibility_action(node, "set_value"_string, value);
    return succeed();
}

extern "C" int32_t elaris_ladybird_accessibility_select(ElarisLadybirdView* handle, int64_t node, int32_t start,
                                                        int32_t end) {
    if (!handle || !on_owner_thread(handle->bridge) || start < 0 || end < 0)
        return fail("invalid accessibility selection");
    auto action = start == end ? "set_caret_offset"_string : "set_selection"_string;
    handle->view->perform_accessibility_text_action(node, move(action), start, end);
    return succeed();
}

void ElarisApplication::display_error_dialog(AK::StringView message) const {
    auto* view = host ? host->focused_view : nullptr;
    if (!view || !view->id) {
        warnln("{}", message);
        return;
    }
    show_external_url(*view, 2, std::string{message.characters_without_null_termination(), message.length()}, {}, {},
                      {});
}

static void emit_permission(ElarisLadybirdView const& handle, PendingPermission const* pending,
                            ElarisLadybirdEventKind kind, int32_t value) {
    if (!handle.bridge->callback)
        return;
    ElarisLadybirdEvent event{};
    event.kind = kind;
    event.view_id = handle.id;
    event.value = value;
    if (!pending) {
        handle.bridge->callback(handle.bridge->context, &event);
        return;
    }
    auto origin = pending->request.top_level_origin.serialize();
    auto key = Web::Permissions::to_string(pending->request.name);
    event.request_id = pending->id;
    auto key_bytes = AK::ByteString(key);
    // Keep the borrowed strings alive through the callback.
    auto origin_bytes = origin.to_byte_string();
    event.text = origin_bytes.characters();
    event.selection = key_bytes.characters();
    event.destination = pending->requesting_origin.c_str();
    handle.bridge->callback(handle.bridge->context, &event);
}

static void emit_permission_prompt(ElarisLadybirdView const& handle) {
    auto const* pending = handle.permissions.empty() ? nullptr : &handle.permissions.front();
    auto value = !pending ? 0 : pending->request.kind == WebView::PermissionPromptKind::Question ? 1 : 2;
    emit_permission(handle, pending, ELARIS_LADYBIRD_PERMISSION_PROMPT, value);
}

static void cancel_permissions(ElarisLadybirdView& handle) {
    if (handle.permissions.empty())
        return;
    auto pending = std::exchange(handle.permissions, {});
    for (auto& item : pending)
        item.reply(Web::Permissions::PromptOutcome::Cancelled);
    emit_permission_prompt(handle);
}

static WebView::CanonicalDocument const* active_permission_document(ElarisLadybirdView const& handle,
                                                                    Web::HTML::CrossProcessId document_id) {
    WebView::CanonicalDocument const* active = nullptr;
    handle.view->traversable().for_each_in_inclusive_subtree([&](auto const& navigable) {
        auto const& document = navigable.active_document();
        if (document.id() != document_id || !document.host())
            return IterationDecision::Continue;
        active = &document;
        return IterationDecision::Break;
    });
    return active;
}

static bool permission_still_pending(ElarisLadybirdView const& handle, PendingPermission const& pending) {
    if (handle.view->session().retired() || !active_permission_document(handle, pending.document))
        return false;
    if (pending.request.kind != WebView::PermissionPromptKind::Question)
        return true;
    auto const& manager = *handle.view->session().permission_manager;
    auto const& request = pending.request;
    return manager.decision_generation(request.name, request.top_level_origin) == pending.generation &&
           manager.effective_state(request.name, request.top_level_origin) == Web::Permissions::EffectiveState::Prompt;
}

static bool permission_supported_by_elaris(Web::Permissions::PermissionName name) {
    using enum Web::Permissions::PermissionName;
    return name == Camera || name == Geolocation || name == Microphone || name == Notifications;
}

static void discard_stale_permissions(ElarisLadybird& bridge) {
    for (auto* handle : bridge.views) {
        auto& prompts = handle->permissions;
        if (prompts.empty())
            continue;
        auto first = prompts.front().id;
        for (auto it = prompts.begin(); it != prompts.end();) {
            if (permission_still_pending(*handle, *it)) {
                ++it;
                continue;
            }
            auto reply = AK::move(it->reply);
            it = prompts.erase(it);
            reply(Web::Permissions::PromptOutcome::Cancelled);
        }
        if (prompts.empty() || prompts.front().id != first)
            emit_permission_prompt(*handle);
    }
}

// Whether the owning profile blocks this permission by default in `session`.
static bool blocked_by_policy(ElarisLadybird const& bridge, WebView::BrowsingSession& session,
                              Web::Permissions::PermissionName name) {
    if (&session == &WebView::Application::default_session())
        return bridge.blocked_by_default.contains(name);
    if (session.is_private() == WebView::IsPrivate::Yes)
        return (bridge.private_blocked ? *bridge.private_blocked : bridge.blocked_by_default).contains(name);
    auto policy = bridge.session_blocked.find(session.id());
    return policy == bridge.session_blocked.end() || policy->second.contains(name);
}

static Optional<Web::Permissions::PermissionName> permission_name(AK::StringView key) {
    return Web::Permissions::permission_name_from_string(key == "location"sv ? "geolocation"sv : key);
}

extern "C" int32_t elaris_ladybird_set_permission_default(ElarisLadybird* bridge, char const* key, int32_t blocked) {
    if (!bridge || !on_owner_thread(bridge) || !key || (blocked != 0 && blocked != 1))
        return fail("invalid default permission");
    if (auto name = permission_name({key, strlen(key)}); name.has_value()) {
        if (blocked)
            bridge->blocked_by_default.insert(*name);
        else
            bridge->blocked_by_default.erase(*name);
    }
    return succeed();
}

static Optional<WebView::PermissionDecision> permission_choice(int32_t choice) {
    if (choice == 1)
        return WebView::PermissionDecision::Allow;
    if (choice == 2)
        return WebView::PermissionDecision::Block;
    return {};
}

extern "C" int32_t elaris_ladybird_set_permission(ElarisLadybird* bridge, char const* site, char const* key,
                                                  int32_t choice) {
    if (!bridge || !on_owner_thread(bridge) || !site || !key || choice < 0 || choice > 2)
        return fail("invalid site permission");
    auto name = permission_name(AK::StringView{key, strlen(key)});
    auto url = URL::Parser::basic_parse(AK::StringView{site, strlen(site)});
    if (name.has_value() && url.has_value() && (url->scheme() == "http"sv || url->scheme() == "https"sv))
        WebView::Application::default_session().permission_manager->set_decision(*name, url->origin(),
                                                                                 permission_choice(choice));
    return succeed();
}

extern "C" int32_t elaris_ladybird_private_site_permission(ElarisLadybirdView* handle, char const* site,
                                                           char const* key, int32_t choice, int32_t* result) {
    if (!handle || !site || !key || !result || choice < -1 || choice > 2)
        return fail("invalid private site permission");
    if (!on_owner_thread(handle->bridge) || handle->view->is_private() != WebView::IsPrivate::Yes)
        return fail("private site permission requires a private view");
    auto name = permission_name(AK::StringView{key, strlen(key)});
    auto url = URL::Parser::basic_parse(AK::StringView{site, strlen(site)});
    if (!name.has_value() || !url.has_value() || (url->scheme() != "http"sv && url->scheme() != "https"sv))
        return fail("invalid private site permission");

    *result = -1;
    auto origin = url->origin();
    if (!origin.is_same_origin(handle->view->permission_origin()))
        return succeed();

    auto& manager = *handle->view->session().permission_manager;
    // An ordinary block binds private views. Do not store an Allow that could take effect only after it is lifted.
    if (choice >= 0) {
        auto const& ordinary = *WebView::Application::default_session().permission_manager;
        if (choice != 1 || ordinary.decision(*name, origin) != WebView::PermissionDecision::Block)
            manager.set_decision(*name, origin, permission_choice(choice));
    }
    auto decision = manager.decision(*name, origin);
    if (decision == WebView::PermissionDecision::Block)
        *result = 2;
    else
        *result = decision.has_value() ? 1 : 0;
    return succeed();
}

extern "C" int32_t elaris_ladybird_set_permissions(ElarisLadybird* bridge, char const* json) {
    if (!bridge || !on_owner_thread(bridge) || !json)
        return fail("invalid site permissions");
    if (bridge->permissions_initialized)
        return succeed();
    auto data = JsonValue::from_string(AK::StringView{json, strlen(json)});
    if (data.is_error() || !data.value().is_array())
        return fail("invalid site permission list");
    for (auto const& row : data.value().as_array().values()) {
        if (!row.is_array() || row.as_array().size() != 3)
            return fail("invalid site permission row");
        auto const& values = row.as_array();
        if (!values.at(0).is_string() || !values.at(1).is_string() || !values.at(2).get_i32().has_value())
            return fail("invalid site permission row");
    }
    auto& manager = *WebView::Application::default_session().permission_manager;
    for (auto name : Web::Permissions::PERMISSION_NAMES) {
        for (auto const& site : manager.site_decisions(name))
            manager.set_decision(name, site.origin, {});
    }
    for (auto const& row : data.value().as_array().values()) {
        auto const& values = row.as_array();
        auto site = values.at(0).as_string().to_byte_string();
        auto key = values.at(1).as_string().to_byte_string();
        elaris_ladybird_set_permission(bridge, site.characters(), key.characters(), values.at(2).get_i32().value());
    }
    bridge->permissions_initialized = true;
    return succeed();
}

extern "C" int32_t elaris_ladybird_reply_to_permission(ElarisLadybirdView* handle, uint64_t id, int32_t choice) {
    if (!handle || !on_owner_thread(handle->bridge) || choice < 0 || choice > 3)
        return fail("invalid permission response");
    if (handle->permissions.empty() || handle->permissions.front().id != id)
        return succeed();
    auto pending = AK::move(handle->permissions.front());
    handle->permissions.pop_front();
    using Outcome = Web::Permissions::PromptOutcome;
    auto outcome = Outcome::Cancelled;
    auto& manager = *handle->view->session().permission_manager;
    auto const& request = pending.request;
    auto before = manager.decision(request.name, request.top_level_origin);
    if (request.kind == WebView::PermissionPromptKind::Question && permission_still_pending(*handle, pending)) {
        if (choice == 1)
            outcome = Outcome::AllowAlways;
        else if (choice == 2)
            outcome = Outcome::Block;
        else if (choice == 3)
            outcome = Outcome::AllowOnce;
    }
    if (request.kind == WebView::PermissionPromptKind::SystemDeniedNotice)
        handle->view->did_show_permission_prompt(request);
    pending.reply(outcome);
    if (outcome != Outcome::Cancelled && &handle->view->session() == &WebView::Application::default_session() &&
        before != permission_choice(choice) &&
        manager.decision(request.name, request.top_level_origin) == permission_choice(choice))
        emit_permission(*handle, &pending, ELARIS_LADYBIRD_PERMISSION_SAVED, choice);
    emit_permission_prompt(*handle);
    return succeed();
}

static uint8_t straight_channel(uint8_t channel, uint8_t alpha, bool premultiplied) {
    if (alpha == 0)
        return 0;
    if (!premultiplied)
        return channel;
    return static_cast<uint8_t>(std::min(255, (channel * 255 + alpha / 2) / alpha));
}

// The bitmap's pixels as straight-alpha RGBA8 rows.
static std::vector<uint8_t> straight_rgba(Gfx::Bitmap const& bitmap, SnapshotCrop crop) {
    auto const [left, source_width, source_height, width, height] = crop;
    std::vector<uint8_t> rgba;
    if (width <= 0 || height <= 0)
        return rgba;
    auto const row_bytes = static_cast<size_t>(width) * 4;
    auto const premultiplied = bitmap.alpha_type() == Gfx::AlphaType::Premultiplied;
    rgba.resize(row_bytes * static_cast<size_t>(height));
    for (int y = 0; y < height; ++y) {
        for (int x = 0; x < width; ++x) {
            auto source_x = left + static_cast<int>((int64_t{2} * x + 1) * source_width / (int64_t{2} * width));
            auto source_y = static_cast<int>((int64_t{2} * y + 1) * source_height / (int64_t{2} * height));
            auto color = bitmap.get_pixel(source_x, source_y);
            auto alpha = color.alpha();
            auto offset = static_cast<size_t>(y) * row_bytes + static_cast<size_t>(x) * 4;
            rgba[offset] = straight_channel(color.red(), alpha, premultiplied);
            rgba[offset + 1] = straight_channel(color.green(), alpha, premultiplied);
            rgba[offset + 2] = straight_channel(color.blue(), alpha, premultiplied);
            rgba[offset + 3] = alpha;
        }
    }
    return rgba;
}

// Raises an event carrying `bitmap`'s pixels, or none when it has none.
static void emit_bitmap_to(ElarisLadybird& bridge, uint64_t view_id, ElarisLadybirdEventKind kind,
                           Gfx::Bitmap const* bitmap, uint64_t request, char const* label, int value,
                           char const* selection) {
    if (!bridge.callback)
        return;
    ElarisLadybirdEvent event{};
    event.kind = kind;
    event.view_id = view_id;
    event.request_id = request;
    event.text = label;
    event.value = value;
    event.selection = selection;
    std::vector<uint8_t> rgba;
    auto width = bitmap ? bitmap->width() : 0;
    auto height = bitmap ? bitmap->height() : 0;
    SnapshotCrop crop{0, width, height, width, height};
    if (kind == ELARIS_LADYBIRD_SNAPSHOT && width > 0 && height > 0) {
        crop = snapshot_crop(width, height);
        auto color = snapshot_edge_color(width, height, [&](int x, int y) {
            auto pixel = bitmap->get_pixel(x, y);
            auto premultiplied = bitmap->alpha_type() == Gfx::AlphaType::Premultiplied;
            return std::array<uint8_t, 3>{straight_channel(pixel.red(), pixel.alpha(), premultiplied),
                                          straight_channel(pixel.green(), pixel.alpha(), premultiplied),
                                          straight_channel(pixel.blue(), pixel.alpha(), premultiplied)};
        });
        event.value = (1 << 24) | (int32_t{color[0]} << 16) | (int32_t{color[1]} << 8) | color[2];
        width = crop.width;
        height = crop.height;
    }
    if (bitmap)
        rgba = straight_rgba(*bitmap, crop);
    if (!rgba.empty()) {
        event.favicon_rgba = rgba.data();
        event.favicon_width = width;
        event.favicon_height = height;
        event.favicon_stride = width * 4;
    }
    bridge.callback(bridge.context, &event);
}

static void emit_bitmap(ElarisLadybirdView const* view, ElarisLadybirdEventKind kind, Gfx::Bitmap const* bitmap,
                        uint64_t request = 0, char const* label = "", int value = 0, char const* selection = nullptr) {
    emit_bitmap_to(*view->bridge, view->id, kind, bitmap, request, label, value, selection);
}

static void emit_favicon(ElarisLadybirdView const* view, Optional<Gfx::Bitmap const&> favicon) {
    emit_bitmap(view, ELARIS_LADYBIRD_FAVICON, favicon.has_value() ? &*favicon : nullptr);
}

class PlaybackObserver final : public WebView::MediaSessionPlatformBackend {
  public:
    explicit PlaybackObserver(ElarisLadybird& bridge) : m_bridge(bridge) {}

    void update(Optional<WebView::NowPlayingState> const&) override {
        m_bridge.playback_dirty = true;
    }

  private:
    ElarisLadybird& m_bridge;
};

static void sync_playback(ElarisLadybird& bridge) {
    if (!std::exchange(bridge.playback_dirty, false) && (!bridge.playback_timer || bridge.playback_timer->is_active()))
        return;
    auto& sessions = s_application->media_session_coordinator();
    auto now = MonotonicTime::now();
    size_t sources = 0;
    bool advancing = false;
    for (auto* handle : bridge.views) {
        auto state = sessions.state_for_view(handle->view->view_id());
        auto& previous = handle->playback;
        if (!state.has_value()) {
            if (previous.has_value()) {
                previous.clear();
                emit(handle, ELARIS_LADYBIRD_PLAYBACK);
            }
            continue;
        }
        auto info = WebView::now_playing_info_for(state, now);
        ++sources;
        bool playing = info.playback_status == WebView::NowPlayingPlaybackStatus::Playing;
        advancing |= playing && info.commands.change_playback_position;
        double second = std::floor(info.elapsed_time.value_or(0.0));
        if (previous.has_value() && *previous == *state && second == handle->playback_second)
            continue;
        JsonObject data;
        data.set("title"sv, info.title);
        data.set("artist"sv, info.artist);
        data.set("playing"sv, playing);
        data.set("previous"sv, info.commands.previous_track);
        data.set("next"sv, info.commands.next_track);
        if (info.commands.change_playback_position && info.elapsed_time.has_value() && *info.duration > 0) {
            data.set("duration"sv, *info.duration);
            data.set("elapsed"sv, *info.elapsed_time);
        }
        auto json = data.serialized().to_byte_string();
        emit(handle, ELARIS_LADYBIRD_PLAYBACK, {json.characters(), json.length()});
        if (previous.has_value() ? !WebView::same_artwork(state->artwork, previous->artwork) : !!state->artwork)
            emit_bitmap(handle, ELARIS_LADYBIRD_ARTWORK, state->artwork.ptr());
        previous = AK::move(state);
        handle->playback_second = second;
    }
    if (sources < 2 && !advancing) {
        bridge.playback_timer = nullptr;
        return;
    }
    if (!bridge.playback_timer)
        bridge.playback_timer = Core::Timer::create_single_shot(AK::Duration::from_seconds(1), [] {});
    bridge.playback_timer->restart();
}

static std::string to_utf8(AK::Utf16String const& value) {
    auto utf8 = value.to_utf8();
    return {reinterpret_cast<char const*>(utf8.bytes().data()), utf8.bytes().size()};
}

static void emit_page_dialog(ElarisLadybirdView const& handle) {
    if (!handle.bridge->callback)
        return;
    auto const& dialog = handle.dialog;
    auto prompt = to_utf8(dialog.prompt_text);
    ElarisLadybirdEvent event{};
    event.kind = ELARIS_LADYBIRD_PAGE_DIALOG;
    event.view_id = handle.id;
    event.request_id = dialog.id;
    event.value = dialog.kind;
    event.text = dialog.message.c_str();
    event.selection = prompt.c_str();
    handle.bridge->callback(handle.bridge->context, &event);
}

static void finish_page_dialog(ElarisLadybirdView& handle, bool accepted, Utf16String response = {}) {
    auto dialog = AK::move(handle.dialog);
    handle.dialog = {};
    switch (dialog.kind) {
    case ELARIS_LADYBIRD_DIALOG_CLOSED:
        return;
    case ELARIS_LADYBIRD_DIALOG_ALERT:
        handle.view->alert_closed();
        break;
    case ELARIS_LADYBIRD_DIALOG_CONFIRM:
        handle.view->confirm_closed(accepted);
        break;
    case ELARIS_LADYBIRD_DIALOG_PROMPT:
        handle.view->prompt_closed(accepted ? Optional<Utf16String>{AK::move(response)} : Optional<Utf16String>{});
        break;
    case ELARIS_LADYBIRD_DIALOG_BEFORE_UNLOAD:
        dialog.before_unload(accepted);
        break;
    }
    emit_page_dialog(handle);
}

static void show_page_dialog(ElarisLadybirdView& handle, ElarisLadybirdDialogKind kind, std::string message,
                             Utf16String prompt_text = {}, AK::Function<void(bool)> before_unload = {}) {
    finish_page_dialog(handle, false);
    handle.dialog = {++handle.bridge->next_request, kind, AK::move(message), AK::move(prompt_text),
                     AK::move(before_unload)};
    if (handle.bridge->callback)
        emit_page_dialog(handle);
    else
        finish_page_dialog(handle, kind == ELARIS_LADYBIRD_DIALOG_BEFORE_UNLOAD);
}

static void cancel_form_picker(ElarisLadybirdView& handle, bool notify_page) {
    auto picker = handle.picker;
    handle.picker = FormPicker::None;
    handle.picker_id = 0;
    auto select_request_id = handle.select_request_id;
    handle.select_request_id = 0;
    handle.picker_document.clear();
    handle.picker_options.clear();
    handle.picker_allows_multiple = false;
    if (picker == FormPicker::None)
        return;
    if (notify_page) {
        switch (picker) {
        case FormPicker::None:
            break;
        case FormPicker::File:
            handle.view->file_picker_closed({});
            break;
        case FormPicker::Color:
            handle.view->color_picker_update({}, Web::HTML::ColorPickerUpdateState::Closed);
            break;
        case FormPicker::Date:
            handle.view->date_picker_closed({});
            break;
        case FormPicker::Select:
            handle.view->select_dropdown_closed(select_request_id, {});
            break;
        }
    }
    emit(&handle, ELARIS_LADYBIRD_FORM_PICKER);
}

static void show_form_picker(ElarisLadybirdView& handle, FormPicker picker, AK::JsonObject const& payload) {
    handle.picker = picker;
    handle.picker_id = ++handle.bridge->next_request;
    handle.picker_document = handle.view->traversable().active_document().id();
    if (!handle.bridge->callback) {
        cancel_form_picker(handle, true);
        return;
    }
    auto json = payload.serialized().to_byte_string();
    ElarisLadybirdEvent event{};
    event.kind = ELARIS_LADYBIRD_FORM_PICKER;
    event.view_id = handle.id;
    event.request_id = handle.picker_id;
    event.text = json.characters();
    handle.bridge->callback(handle.bridge->context, &event);
}

static void install_form_pickers(ElarisLadybirdView& handle) {
    handle.view->on_request_file_picker = [&handle](auto const& filter, auto multiple) {
        if (handle.picker == FormPicker::File)
            return;
        cancel_form_picker(handle, true);
        AK::JsonArray extensions;
        for (auto const& item : filter.filters) {
            if (auto const* extension = item.template get_pointer<Web::HTML::FileFilter::Extension>())
                extensions.must_append(extension->value.to_utf8());
        }
        AK::JsonObject payload;
        payload.set("kind"sv, "file"sv);
        handle.picker_allows_multiple = multiple == Web::HTML::AllowMultipleFiles::Yes;
        payload.set("multiple"sv, handle.picker_allows_multiple);
        payload.set("extensions"sv, AK::move(extensions));
        show_form_picker(handle, FormPicker::File, payload);
    };
    handle.view->on_request_color_picker = [&handle](auto color) {
        if (handle.picker == FormPicker::Color)
            return;
        cancel_form_picker(handle, true);
        AK::JsonObject payload;
        payload.set("kind"sv, "color"sv);
        payload.set("value"sv,
                    MUST(String::formatted("#{:02x}{:02x}{:02x}", color.red(), color.green(), color.blue())));
        show_form_picker(handle, FormPicker::Color, payload);
    };
    handle.view->on_request_date_picker = [&handle](auto const& type, auto const& value, auto const& minimum,
                                                    auto const& maximum) {
        if (handle.picker == FormPicker::Date)
            return;
        cancel_form_picker(handle, true);
        AK::JsonObject payload;
        payload.set("kind"sv, "date"sv);
        payload.set("input_type"sv, type.to_utf8());
        payload.set("value"sv, value.to_utf8());
        payload.set("minimum"sv, minimum.to_utf8());
        payload.set("maximum"sv, maximum.to_utf8());
        show_form_picker(handle, FormPicker::Date, payload);
    };
    handle.view->on_close_select_dropdown = [&handle] {
        if (handle.picker == FormPicker::Select)
            cancel_form_picker(handle, false);
    };
    handle.view->on_request_select_dropdown = [&handle](u64 request_id, auto position, auto minimum_width, float,
                                                        auto items) {
        // An updated menu supersedes the earlier UI but must not dismiss the new request.
        cancel_form_picker(handle, handle.picker != FormPicker::Select);
        handle.select_request_id = request_id;
        AK::JsonArray rows;
        auto append_option = [&](auto const& option) {
            AK::JsonObject row;
            row.set("kind"sv, "option"sv);
            row.set("id"sv, option.id);
            row.set("label"sv, option.label.to_utf8());
            row.set("disabled"sv, option.disabled);
            row.set("selected"sv, option.selected);
            if (!option.disabled)
                handle.picker_options.push_back(option.id);
            rows.must_append(AK::move(row));
        };
        for (auto const& item : items) {
            item.visit([&](Web::HTML::SelectItemOption const& option) { append_option(option); },
                       [&](Web::HTML::SelectItemOptionGroup const& group) {
                           AK::JsonObject row;
                           row.set("kind"sv, "group"sv);
                           row.set("label"sv, group.label.to_utf8());
                           rows.must_append(AK::move(row));
                           for (auto const& option : group.items)
                               append_option(option);
                       },
                       [&](Web::HTML::SelectItemSeparator const&) {
                           AK::JsonObject row;
                           row.set("kind"sv, "separator"sv);
                           rows.must_append(AK::move(row));
                       });
        }
        AK::JsonObject payload;
        payload.set("kind"sv, "select"sv);
        payload.set("x"sv, position.x());
        payload.set("y"sv, position.y());
        payload.set("minimum_width"sv, minimum_width);
        payload.set("rows"sv, AK::move(rows));
        show_form_picker(handle, FormPicker::Select, payload);
    };
}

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

#if defined(AK_OS_MACOS)
// Pauses the media a view is playing, and resumes only what such a pause stopped, so the media keys act on what the
// person was watching.
static constexpr auto pause_media_script = R"js((() => {
    for (const media of document.querySelectorAll('video, audio')) {
        if (!media.paused) {
            media.__elarisResume = true;
            media.pause();
        }
    }
})())js"sv;

static constexpr auto resume_media_script = R"js((() => {
    for (const media of document.querySelectorAll('video, audio')) {
        if (media.__elarisResume) {
            media.__elarisResume = false;
            const playing = media.play();
            if (playing && playing.catch)
                playing.catch(() => {});
        }
    }
})())js"sv;

// Runs on the owner thread. The media playing in a tab is the target, and failing that the focused tab is.
static void media_command(ElarisLadybird& bridge, Elaris::MediaCommand command) {
    ElarisLadybirdView* target = nullptr;
    for (auto* view : bridge.views) {
        if (!view->picture_in_picture && view->view->is_playing_audio()) {
            target = view;
            break;
        }
    }
    if (!target && bridge.focused_view && !bridge.focused_view->picture_in_picture)
        target = bridge.focused_view;
    if (!target)
        return;
    bool pause = command == Elaris::MediaCommand::Pause ||
                 (command == Elaris::MediaCommand::Toggle && target->view->is_playing_audio());
    target->view->run_javascript(MUST(String::from_utf8(pause ? pause_media_script : resume_media_script)));
}
#endif

// Shows the playing tab in Now Playing, or clears it when no tab is playing.
static void update_now_playing(ElarisLadybird& bridge) {
#if defined(AK_OS_MACOS)
    if (!bridge.media_controls)
        return;
    for (auto const* view : bridge.views) {
        if (!view->picture_in_picture && view->view->is_playing_audio()) {
            bridge.media_controls->set_now_playing(to_utf8(view->view->title()), true);
            return;
        }
    }
    bridge.media_controls->clear_now_playing();
#else
    (void)bridge;
#endif
}

// Ladybird finds its helper processes and resources relative to the directory the application runs from. A packaged
// Elaris keeps them beside its executable (macOS) or under its prefix's libexec (Linux), so use that layout when it is
// present. Development runs fall back to the build tree the bridge was compiled in.
static Optional<AK::ByteString> helper_directory() {
    auto executable = Core::System::current_executable_path();
    if (executable.is_error())
        return Optional<AK::ByteString>{ELARIS_LADYBIRD_HELPER_DIR};
    auto directory = AK::LexicalPath::dirname(executable.value());
    auto packaged = [](AK::ByteString const& candidate) {
        return FileSystem::exists(AK::LexicalPath::join(candidate, "ladybird-render"sv).string());
    };
    if (packaged(directory))
        return Optional<AK::ByteString>{directory};
    if (packaged(AK::LexicalPath::join(directory, ".."sv, "libexec"sv).string()))
        return Optional<AK::ByteString>{directory};
    return Optional<AK::ByteString>{ELARIS_LADYBIRD_HELPER_DIR};
}

extern "C" void elaris_ladybird_set_dev_options(uint32_t options) {
    s_dev_options = options;
}

extern "C" void elaris_ladybird_set_presentation_device(uint64_t device, uint64_t const* modifiers, size_t count) {
#if defined(AK_OS_LINUX)
#if defined(USE_VULKAN_DMABUF_IMAGES)
    s_presentation_gpu = Elaris::presentation_gpu_identity(static_cast<dev_t>(device));
#else
    (void)device;
#endif
    s_presentation_modifiers.clear();
    if (modifiers) {
        for (size_t index = 0; index < count; ++index)
            s_presentation_modifiers.append(modifiers[index]);
    }
#else
    (void)device;
    (void)modifiers;
    (void)count;
#endif
}

extern "C" void elaris_ladybird_request_gpu_frames(int32_t requested) {
#if defined(AK_OS_LINUX)
    s_gpu_frames_requested = requested != 0;
#else
    // macOS views ask for GPU frames one by one (elaris_ladybird_set_gpu_frames).
    (void)requested;
#endif
}

static std::filesystem::path private_downloads_root();

extern "C" int32_t elaris_ladybird_create(char const* resource_dir, char const* profile_dir,
                                          ElarisLadybirdEventCallback callback, void* context,
                                          ElarisLadybird** out_bridge) {
    if (out_bridge)
        *out_bridge = nullptr;
    if (!profile_dir || !out_bridge)
        return fail("profile_dir and out_bridge are required");
    if (s_application)
        return fail("Ladybird is already initialized in this process");
    if (s_event_loop_thread != std::thread::id{} && s_event_loop_thread != std::this_thread::get_id())
        return fail("Ladybird must be initialized on the event loop's original thread");
    if (!s_event_loop && Core::EventLoop::is_running()) {
        s_event_loop = &Core::EventLoop::current();
        s_event_loop_thread = std::this_thread::get_id();
    }

    if (resource_dir)
        WebView::s_ladybird_resource_root = resource_dir;
    s_download_directory_override.clear();
    if (s_dev_options & ELARIS_LADYBIRD_DEV_TEST_LOCATION) {
        Core::GeolocationProvider::set_provider_functions(
            []() -> ErrorOr<NonnullOwnPtr<Core::GeolocationProvider>> { return make<TestLocationProvider>(); },
            [] { return true; });
    }

    // Headless manual mode initializes Ladybird without starting its blocking execute() loop.
    AK::StringView arguments[]{
        "elaris"sv,
        "--headless=manual"sv,
        "--profile-path"sv,
        AK::StringView(profile_dir, std::char_traits<char>::length(profile_dir)),
    };
    // Emulated x86_64 containers cannot start the sandbox's file broker, so their tests opt out of it.
    AK::StringView sandbox_free_arguments[]{
        "elaris"sv,
        "--headless=manual"sv,
        "--profile-path"sv,
        AK::StringView(profile_dir, std::char_traits<char>::length(profile_dir)),
        "--disable-sandbox"sv,
    };
    bool const sandbox_free = (s_dev_options & ELARIS_LADYBIRD_DEV_SANDBOX_OFF) != 0;
    Main::Arguments main_arguments{
        0, nullptr, sandbox_free ? Span<AK::StringView>{sandbox_free_arguments} : Span<AK::StringView>{arguments}};
#ifdef ELARIS_BUILD_SMOKE_TESTS
    Vector<AK::StringView> fixture_arguments;
    if (auto* ca = ::getenv("ELARIS_TEST_CA")) {
        for (auto arg : main_arguments.strings)
            fixture_arguments.append(arg);
        fixture_arguments.append("--certificate"sv);
        fixture_arguments.append(AK::StringView(ca, std::strlen(ca)));
        main_arguments.strings = fixture_arguments.span();
    }
#endif
    auto application = ElarisApplication::create(main_arguments, helper_directory());
    if (application.is_error()) {
        if (Core::EventLoop::is_running()) {
            s_event_loop = &Core::EventLoop::current();
            s_event_loop_thread = std::this_thread::get_id();
        }
        return fail("Ladybird application initialization failed");
    }

    s_application = application.release_value();
    // Ladybird's platform initialization during create() resets the root from its own search, so set it again.
    if (resource_dir)
        WebView::s_ladybird_resource_root = resource_dir;
    s_event_loop = &Core::EventLoop::current();
    s_event_loop_thread = std::this_thread::get_id();
    // Pages receive gamepads from this source, which SDL starts only once a page asks for them.
    WebView::GamepadManager::the().set_source(make<Gamepad::SDLGamepadSource>(Gamepad::IgnoreSystemGamepads::No));
#if defined(ELARIS_HAS_TRANSLATOR)
    // The translator answers on the event loop, which only exists once the application does.
    s_application->set_translator(Ladybird::create_platform_translator());
#endif
    *out_bridge = new ElarisLadybird{
        .callback = callback,
        .context = context,
        .owner_thread = std::this_thread::get_id(),
        .views = {},
        .download_observer = nullptr,
        .next_request = 0,
        .permissions_initialized = false,
        .blocked_by_default = {},
        .session_blocked = {},
        .private_blocked = {},
        .private_force_dark_overrides = {},
        .session_force_dark = {},
        .focused_view = nullptr,
#if defined(AK_OS_MACOS)
        .media_link = nullptr,
        .media_controls = nullptr,
#endif
    };
    s_application->host = *out_bridge;
    s_application->set_media_session_platform_backend(make<PlaybackObserver>(**out_bridge));
    // What an earlier process left behind, found by its unheld lock and never by name or age.
    (void)Elaris::PrivateDownloads::recover(private_downloads_root());
#if defined(AK_OS_MACOS)
    auto* bridge = *out_bridge;
    bridge->media_link = std::make_shared<OwnerLink>();
    bridge->media_controls =
        Elaris::MediaControls::create([link = bridge->media_link, bridge](Elaris::MediaCommand command) {
            post_to_owner(link, [bridge, command] { media_command(*bridge, command); });
        });
#endif
    (*out_bridge)->download_observer =
        std::make_unique<ElarisDownloadObserver>(**out_bridge, s_application->file_downloader());
    return succeed();
}

extern "C" int32_t elaris_ladybird_set_download_directory(ElarisLadybird* bridge, char const* path) {
    if (!bridge)
        return fail("bridge is required");
    if (!on_owner_thread(bridge))
        return fail("download directory must be set on the initialization thread");
    if (!path) {
        s_download_directory_override.clear();
        return succeed();
    }
    AK::LexicalPath directory{AK::ByteString{path}};
    if (!directory.is_absolute())
        return fail("download directory must be an absolute path");
    s_download_directory_override = directory.string();
    return succeed();
}

extern "C" int32_t elaris_ladybird_start_download(ElarisLadybird* bridge, char const* input_url,
                                                  char const* suggested_filename, uint64_t* out_download_id) {
    if (out_download_id)
        *out_download_id = 0;
    if (!bridge || !input_url || !out_download_id)
        return fail("bridge, URL, and download id output are required");
    if (!on_owner_thread(bridge))
        return fail("download must start on the initialization thread");
    auto parsed = URL::Parser::basic_parse(AK::StringView(input_url, std::char_traits<char>::length(input_url)));
    if (!parsed.has_value() || !parsed->scheme().is_one_of("http"sv, "https"sv))
        return fail("download URL must use HTTP or HTTPS");

    auto filename =
        suggested_filename && suggested_filename[0] ? AK::ByteString{suggested_filename} : parsed->basename();
    if (filename.is_empty())
        filename = AK::ByteString{"download"};
    auto destination = s_application->default_path_for_downloaded_file(filename);
    if (destination.is_error())
        return fail("could not select a destination in the Downloads directory");

    *out_download_id = s_application->file_downloader().download_file(
        WebView::IsPrivate::No, parsed.value(), destination.release_value(),
        WebView::FileDownloader::MayReplaceDestination::No);
    return succeed();
}

extern "C" int32_t elaris_ladybird_start_download_to(ElarisLadybird* bridge, char const* input_url,
                                                     char const* destination, uint64_t* out_download_id) {
    if (out_download_id)
        *out_download_id = 0;
    if (!bridge || !input_url || !destination || !destination[0] || !out_download_id)
        return fail("bridge, URL, destination, and download id output are required");
    if (!on_owner_thread(bridge))
        return fail("download must start on the initialization thread");
    auto parsed = URL::Parser::basic_parse(AK::StringView(input_url, std::char_traits<char>::length(input_url)));
    if (!parsed.has_value() || !parsed->scheme().is_one_of("http"sv, "https"sv))
        return fail("download URL must use HTTP or HTTPS");

    // The user chose this path in a save dialog, so an existing file there is replaced.
    *out_download_id = s_application->file_downloader().download_file(
        WebView::IsPrivate::No, parsed.value(), AK::LexicalPath{destination},
        WebView::FileDownloader::MayReplaceDestination::Yes);
    return succeed();
}

extern "C" int32_t elaris_ladybird_cancel_download(ElarisLadybird* bridge, uint64_t download_id) {
    if (!bridge)
        return fail("bridge is required");
    if (!on_owner_thread(bridge))
        return fail("download cancellation must run on the initialization thread");
    s_application->file_downloader().cancel_download(download_id);
    return succeed();
}

extern "C" int32_t elaris_ladybird_pause_download(ElarisLadybird* bridge, uint64_t download_id, int32_t pause) {
    if (!bridge || !on_owner_thread(bridge))
        return fail("pausing a download must run on the initialization thread");
    if (pause)
        s_application->file_downloader().pause_download(download_id);
    else
        s_application->file_downloader().resume_download(download_id);
    return succeed();
}

extern "C" int32_t elaris_ladybird_suspend_downloads(ElarisLadybird* bridge) {
    if (!bridge || !on_owner_thread(bridge))
        return fail("download shutdown must run on the initialization thread");
    // Resumable transfers pause, so Ladybird restores them next launch; the rest cannot continue.
    auto& downloader = s_application->file_downloader();
    downloader.pause_active_downloads();
    downloader.cancel_unresumable_downloads();
    return succeed();
}

extern "C" int32_t elaris_ladybird_cancel_active_downloads(ElarisLadybird* bridge) {
    if (!bridge)
        return fail("bridge is required");
    if (!on_owner_thread(bridge))
        return fail("download shutdown must run on the initialization thread");
    Vector<u64> active_ids;
    for (auto const& download : s_application->file_downloader().downloads()) {
        if (WebView::FileDownloader::status_is_active(download.status))
            active_ids.append(download.id);
    }
    for (auto id : active_ids)
        s_application->file_downloader().cancel_download(id);
    return succeed();
}

static int32_t create_view(ElarisLadybird* bridge, uint64_t view_id, WebView::BrowsingSession& session,
                           ElarisLadybirdView** out_view, WebView::CanonicalTraversable* popup = nullptr,
                           WebView::ViewImplementation* owner = nullptr) {
    if (out_view)
        *out_view = nullptr;
    if (!bridge || !out_view || !s_application)
        return fail("invalid bridge or output pointer");
    if (!on_owner_thread(bridge))
        return fail("view creation must run on the initialization thread");
    if (session.retired())
        return fail("session has retired");
    if (bridge->clearing.contains(session.id()))
        return fail("session is clearing");
    auto theme = load_page_theme();
    if (theme.is_error())
        return fail("could not load Ladybird's Default.ini theme");

    auto size =
        owner ? WebView::ExtensionPopup::minimum_size.to_type<Web::DevicePixels>() : Web::DevicePixelSize{1024, 768};
    auto result = ElarisWebView::create(theme.release_value(), size, session, popup, owner);
    if (result.is_error())
        return fail("could not initialize Ladybird view");
    auto view = result.release_value();
    auto* handle = new ElarisLadybirdView{.bridge = bridge, .id = view_id, .view = AK::move(view)};
    bridge->views.push_back(handle);
    s_application->send_extensions(*handle);
    handle->view->on_activate_tab_and_window = [handle] { emit(handle, ELARIS_LADYBIRD_ACTIVATE); };
    if (session.is_private() == WebView::IsPrivate::Yes) {
        auto const& content_settings = WebView::Application::settings().content_settings();
        handle->view->set_private_force_dark_settings(content_settings.enable_force_dark,
                                                      bridge->private_force_dark_overrides);
    }
    if (auto dark = bridge->session_force_dark.find(session.id()); dark != bridge->session_force_dark.end())
        handle->view->set_force_dark_settings(dark->second.enabled, dark->second.overrides);
    // The callbacks live in the view, which the handle owns, so they never outlive it.

    install_form_pickers(*handle);
    handle->passkeys =
        std::make_unique<Elaris::PasskeyPrompter>(*handle->view, [handle](uint64_t id, std::string const& json) {
            emit(handle, ELARIS_LADYBIRD_PASSKEY, json, !json.empty(), id);
        });
    handle->view->on_request_permission = [handle](auto const& request, auto reply) {
        if (!permission_supported_by_elaris(request.name) || request.is_file || request.top_level_origin.is_opaque() ||
            !handle->bridge->callback || handle->view->session().retired() ||
            blocked_by_policy(*handle->bridge, handle->view->session(), request.name)) {
            reply(Web::Permissions::PromptOutcome::Cancelled);
            return;
        }
        auto id = request.document_id.value_or(handle->view->traversable().active_document().id());
        auto* document = active_permission_document(*handle, id);
        if (!document) {
            reply(Web::Permissions::PromptOutcome::Cancelled);
            return;
        }
        auto origin = document->origin().serialize().to_byte_string();
        auto generation =
            handle->view->session().permission_manager->decision_generation(request.name, request.top_level_origin);
        handle->permissions.push_back(
            {++handle->bridge->next_request, id, request, generation, AK::move(reply), origin.characters()});
        if (handle->permissions.size() == 1)
            emit_permission_prompt(*handle);
    };
    handle->view->on_cancel_permission_prompt = [handle](auto const& request) {
        auto& permissions = handle->permissions;
        if (permissions.empty())
            return;
        auto first = permissions.front().id;
        std::erase_if(permissions, [&](auto const& pending) { return pending.request.is_same_request_as(request); });
        if (permissions.empty() || permissions.front().id != first)
            emit_permission_prompt(*handle);
    };
    install_accessibility(*handle);
    handle->view->on_request_external_url_confirmation = [handle](auto const& url, auto const& origin,
                                                                  auto const& application, auto reply) {
        if (!handle->id) {
            reply(false);
            return;
        }
        show_external_url(*handle, 1, to_utf8(url), origin.serialize().to_byte_string().characters(),
                          application.application_name().to_byte_string().characters(), AK::move(reply));
    };
    handle->view->on_tab_indicator_change = [handle](WebView::TabIndicator indicator, bool visible) {
        switch (indicator) {
        case WebView::TabIndicator::UsingLocation:
            emit(handle, ELARIS_LADYBIRD_PERMISSION_USE, "location", visible);
            break;
        case WebView::TabIndicator::UsingMicrophone:
            emit(handle, ELARIS_LADYBIRD_PERMISSION_USE, "microphone", visible);
            break;
        case WebView::TabIndicator::UsingCamera:
            emit(handle, ELARIS_LADYBIRD_PERMISSION_USE, "camera", visible);
            break;
        case WebView::TabIndicator::PlayingAudio:
            emit(handle, ELARIS_LADYBIRD_PLAYING_AUDIO, {}, visible);
            update_now_playing(*handle->bridge);
            break;
        }
    };
    handle->view->on_new_web_view = [handle](auto activate, auto const&, auto& traversable) -> String {
        // The popup gets Ladybird's actual traversable, so window.opener and the returned WindowProxy
        // continue to work. A pending popup has no host view id until the tab strip adopts it.
        if (!handle->id || !handle->bridge->callback)
            return {};
        ElarisLadybirdView* child{};
        if (create_view(handle->bridge, 0, handle->view->session(), &child, &traversable) != 0)
            return {};
        child->popup_source = handle;
        child->popup_request = ++handle->bridge->next_request;
        ElarisLadybirdEvent event{};
        event.kind = ELARIS_LADYBIRD_POPUP;
        event.view_id = handle->id;
        event.request_id = child->popup_request;
        event.value = activate == Web::HTML::ActivateTab::Yes;
        handle->bridge->callback(handle->bridge->context, &event);
        return child->view->handle();
    };
    if (popup) {
        handle->view->on_close = [handle] {
            handle->popup_closed = true;
            handle->passkeys->abandon();
            cancel_permissions(*handle);
            cancel_external_url(*handle);
            emit(handle, ELARIS_LADYBIRD_POPUP_CLOSED);
        };
    }
    handle->view->on_finish_handling_mouse_event = [handle](auto const& event, auto result) {
        if (event.type == Web::MouseEvent::Type::MouseWheel)
            emit(handle, ELARIS_LADYBIRD_WHEEL_RESULT, {},
                 result == Web::EventResult::Cancelled
                     ? 1
                     : (result == Web::EventResult::HandledScrolledHorizontally ? 2 : 0));
    };
    handle->view->on_fullscreen_window = [handle] { set_web_fullscreen(*handle, true); };
    handle->view->on_exit_fullscreen_window = [handle] { set_web_fullscreen(*handle, false); };
    handle->view->on_request_alert = [handle](auto const& message) {
        show_page_dialog(*handle, ELARIS_LADYBIRD_DIALOG_ALERT, to_utf8(message));
    };
    handle->view->on_request_confirm = [handle](auto const& message) {
        show_page_dialog(*handle, ELARIS_LADYBIRD_DIALOG_CONFIRM, to_utf8(message));
    };
    handle->view->on_request_prompt = [handle](auto const& message, auto const& default_text) {
        show_page_dialog(*handle, ELARIS_LADYBIRD_DIALOG_PROMPT, to_utf8(message), default_text);
    };
    handle->view->on_request_before_unload = [handle](auto const& source, auto complete) {
        show_page_dialog(*handle, ELARIS_LADYBIRD_DIALOG_BEFORE_UNLOAD,
                         {reinterpret_cast<char const*>(source.bytes().data()), source.bytes().size()}, {},
                         AK::move(complete));
    };
    handle->view->on_request_set_prompt_text = [handle](auto const& text) {
        if (handle->dialog.kind == ELARIS_LADYBIRD_DIALOG_PROMPT) {
            handle->dialog.prompt_text = text;
            emit_page_dialog(*handle);
        }
    };
    handle->view->on_request_accept_dialog = [handle] {
        finish_page_dialog(*handle, true, handle->dialog.prompt_text);
    };
    handle->view->on_request_dismiss_dialog = [handle] { finish_page_dialog(*handle, false); };
    handle->view->on_before_browser_initiated_navigation = [handle] {
        ++*handle->snapshot_generation;
        finish_page_dialog(*handle, false);
        cancel_form_picker(*handle, true);
    };
    handle->view->on_link_hover = [handle](auto const& url) {
        emit(handle, ELARIS_LADYBIRD_HOVERED_LINK, to_utf8(url));
    };
    handle->view->on_link_unhover = [handle] { emit(handle, ELARIS_LADYBIRD_HOVERED_LINK); };
    handle->view->on_enter_tooltip_area = [handle](auto const& tooltip) {
        emit(handle, ELARIS_LADYBIRD_TOOLTIP, {tooltip.characters(), tooltip.length()});
    };
    handle->view->on_leave_tooltip_area = [handle] { emit(handle, ELARIS_LADYBIRD_TOOLTIP); };
    handle->view->on_cursor_change = [handle](Gfx::Cursor const& cursor) {
        auto const* standard = cursor.get_pointer<Gfx::StandardCursor>();
        auto name = Gfx::standard_cursor_to_string(standard ? *standard : Gfx::StandardCursor::Arrow);
        emit(handle, ELARIS_LADYBIRD_CURSOR, {name.characters_without_null_termination(), name.length()});
    };
    handle->view->on_url_change = [handle](auto const& url) {
        ++*handle->snapshot_generation;
        emit(handle, ELARIS_LADYBIRD_NAVIGATION, to_utf8(url));
    };
    handle->view->on_title_change = [handle](auto const& title) {
        emit(handle, ELARIS_LADYBIRD_TITLE, to_utf8(title));
    };
    handle->view->on_loading_state_change = [handle](bool loading) {
        emit(handle, ELARIS_LADYBIRD_LOADING, {}, loading ? 1 : 0);
    };
    handle->view->on_favicon_change = [handle](Optional<Gfx::Bitmap const&> favicon, Optional<URL::URL const&>) {
        emit_favicon(handle, favicon);
    };
    handle->view->on_ready_to_paint = [handle] { emit(handle, ELARIS_LADYBIRD_FRAME); };
    // A sleeping tab comes back from the session history it reports.
    handle->view->set_reports_session_history(true);
    handle->view->on_discard_requested = [handle] {
        auto& view = *handle->view;
        bool requested = std::exchange(handle->discard_requested_by_host, false);
        if (!requested || s_discarded_tabs.contains(handle->id)) {
            view.did_decline_discard();
            if (requested)
                emit_discard(*handle, false);
            return;
        }
        // Ladybird has the final say, as the tab may have started to do something the user would miss, unless the user
        // asked. A forced sleep keeps the tab's history but not its sessionStorage.
        auto state_id = view.keep_state_for_discarding();
        if (!state_id.has_value() && !handle->discard_forced) {
            emit_discard(*handle, false);
            return;
        }
        s_discarded_tabs[handle->id] = DiscardedTab{view.session().make_weak_ptr(), view.session_history_snapshot(),
                                                    state_id.value_or(0), view.browser_ui_load_url().copy()};
        emit_discard(*handle, true);
    };
    handle->view->on_remote_layer = [handle](u64 context_id) {
        emit(handle, ELARIS_LADYBIRD_REMOTE_LAYER, {}, 0, context_id);
    };
    handle->view->on_navigation_state_change = [handle] {
        emit_translation(*handle);
        auto const& view = *handle->view;
        emit(handle, ELARIS_LADYBIRD_HISTORY, {},
             (view.can_navigate_back() ? ELARIS_LADYBIRD_HISTORY_BACK : 0) |
                 (view.can_navigate_forward() ? ELARIS_LADYBIRD_HISTORY_FORWARD : 0));
    };
    handle->view->on_top_level_navigation_commit = [handle] {
        ++*handle->snapshot_generation;
        cancel_external_url(*handle);
        set_web_fullscreen(*handle, false);
        if (handle->view->zoom_level() != handle->page_zoom)
            handle->view->set_zoom(handle->page_zoom);
        cancel_form_picker(*handle, true);
        emit(handle, ELARIS_LADYBIRD_NAVIGATION_COMMITTED, to_utf8(handle->view->url()));
        if (handle->view->traversable().active_document().creation_url() == URL::about_error())
            emit(handle, ELARIS_LADYBIRD_LOAD_ERROR, "This page could not be loaded.");
    };
    handle->view->on_web_content_crashed = [handle](auto) {
        set_web_fullscreen(*handle, false);
        handle->passkeys->abandon();
        handle->pending_tabs.clear();
        handle->menu_request = 0;
        handle->menu_target.clear();
        handle->menu_image_copyable = false;
        handle->pending_find_requests.clear();
        handle->source_requested = false;
        cancel_permissions(*handle);
        cancel_external_url(*handle);
        emit(handle, ELARIS_LADYBIRD_PERMISSION_USE, "location", false);
        emit(handle, ELARIS_LADYBIRD_PERMISSION_USE, "microphone", false);
        cancel_form_picker(*handle, false);
        handle->dialog = {};
        emit_page_dialog(*handle);
    };
    handle->view->on_crash_overlay_state_change = [handle](bool active) {
        auto const& view = *handle->view;
        if (!active) {
            emit(handle, ELARIS_LADYBIRD_CRASHED, {}, 0);
            return;
        }
        emit(handle, ELARIS_LADYBIRD_CRASHED, view.crash_overlay_failed_url().to_byte_string().characters(),
             view.crash_overlay_is_for_memory_limit() ? 2 : 1);
    };
    handle->view->on_browser_history_traversal_complete = [handle] {
        cancel_form_picker(*handle, true);
        emit(handle, ELARIS_LADYBIRD_NAVIGATION_COMMITTED, to_utf8(handle->view->url()));
    };
    handle->view->on_find_in_page = [handle](size_t current_match_index, Optional<size_t> const& total_match_count) {
        if (!handle->bridge->callback || handle->pending_find_requests.empty())
            return;
        ElarisLadybirdEvent event{};
        event.kind = ELARIS_LADYBIRD_FIND_RESULT;
        event.view_id = handle->id;
        event.text = "";
        event.request_id = handle->pending_find_requests.front();
        handle->pending_find_requests.pop_front();
        event.current_match_index = static_cast<uint64_t>(current_match_index);
        event.has_total_match_count = total_match_count.has_value();
        if (total_match_count.has_value())
            event.total_match_count = static_cast<uint64_t>(*total_match_count);
        handle->bridge->callback(handle->bridge->context, &event);
    };
    handle->view->on_open_tab = [handle](auto navigation, auto activate) {
        if (!handle->bridge->callback)
            return;
        auto url = to_utf8(navigation.url);
        auto request = ++handle->bridge->next_request;
        handle->pending_tabs.emplace(request, AK::move(navigation));
        ElarisLadybirdEvent event{};
        event.kind = activate == Elaris::peek_disposition ? ELARIS_LADYBIRD_PEEK : ELARIS_LADYBIRD_NEW_TAB;
        event.view_id = handle->id;
        event.text = url.c_str();
        event.request_id = request;
        event.value = activate == Web::HTML::ActivateTab::Yes;
        handle->bridge->callback(handle->bridge->context, &event);
    };
    handle->view->on_copy = [handle](ByteString const& selection, bool extension_copy) {
        emit(handle, ELARIS_LADYBIRD_CLIPBOARD, {selection.characters(), selection.length()}, extension_copy);
    };
    handle->view->on_menu = [handle](WebView::ContextMenuRequest menu) {
        if (!handle->bridge->callback)
            return;
        handle->menu_target =
            menu.kind == WebView::ContextMenuKind::Link ? AK::move(menu.link_navigation) : AK::move(menu.navigation);
        handle->menu_image_copyable = menu.kind == WebView::ContextMenuKind::Image && menu.image_can_be_copied;
        auto url = handle->menu_target.has_value() ? to_utf8(handle->menu_target->url) : std::string{};
        auto selection = menu.selected_text.value_or(String{}).to_byte_string();
        ByteString extension_menus;
        if (!menu.extension_menus.is_empty()) {
            AK::JsonArray extensions;
            for (auto const& extension : menu.extension_menus) {
                AK::JsonArray items;
                for (auto const& item : extension.items) {
                    AK::JsonObject object;
                    object.set("id"sv, item.id);
                    if (item.parent_id.has_value())
                        object.set("parent"sv, *item.parent_id);
                    object.set("type"sv, item.type);
                    object.set("title"sv, item.title);
                    object.set("enabled"sv, item.enabled);
                    object.set("checked"sv, item.checked);
                    MUST(items.append(move(object)));
                }
                AK::JsonObject object;
                object.set("id"sv, extension.extension_id);
                object.set("name"sv, extension.extension_name);
                object.set("items"sv, move(items));
                MUST(extensions.append(move(object)));
            }
            extension_menus = extensions.serialized().to_byte_string();
        }
        ElarisLadybirdEvent event{};
        event.extension_menus = extension_menus.is_empty() ? nullptr : extension_menus.characters();
        event.kind = ELARIS_LADYBIRD_CONTEXT_MENU;
        event.view_id = handle->id;
        event.request_id = handle->menu_request = ++handle->bridge->next_request;
        event.text = url.c_str();
        event.selection = selection.characters();
        event.value = (menu.kind == WebView::ContextMenuKind::Image ? 1 : 0) | (menu.is_editable ? 2 : 0) |
                      (handle->menu_image_copyable ? 128 : 0);
        if (menu.kind == WebView::ContextMenuKind::Media && menu.media.has_value()) {
            // Bits 4 to 64: the menu is for media, and what state that media is in.
            event.value |= 4;
            event.value |= menu.media->is_playing ? 8 : 0;
            event.value |= menu.media->is_muted ? 16 : 0;
            event.value |= menu.media->can_enter_picture_in_picture ? 32 : 0;
            event.value |= menu.media->is_picture_in_picture ? 64 : 0;
        }
        handle->bridge->callback(handle->bridge->context, &event);
    };
    handle->view->on_pointer_lock_change = [handle](bool locked, String const&) {
        if (!handle->bridge->callback)
            return;
        ElarisLadybirdEvent event{};
        event.kind = ELARIS_LADYBIRD_POINTER_LOCK;
        event.view_id = handle->id;
        event.value = locked;
        handle->bridge->callback(handle->bridge->context, &event);
    };
    handle->view->on_input_method_state_change = [handle] {
        if (!handle->bridge->callback)
            return;
        auto const& state = handle->view->input_method_state();
        ElarisLadybirdEvent event{};
        event.kind = ELARIS_LADYBIRD_IME_CARET;
        event.view_id = handle->id;
        event.value = state.is_enabled;
        if (state.caret_rect.has_value()) {
            auto rect = state.caret_rect->to_type<int>();
            event.caret[0] = rect.x();
            event.caret[1] = rect.y();
            event.caret[2] = rect.width();
            event.caret[3] = rect.height();
        }
        handle->bridge->callback(handle->bridge->context, &event);
    };
    *out_view = handle;
    return succeed();
}

#if defined(AK_OS_MACOS)
// Shows a view's Picture-in-Picture video in a floating panel. The view is a page of its own, and the panel shows the
// frames it presents. Input and size changes from the panel reach the owner thread, which owns the view.
class ElarisPictureInPictureWindow final : public WebView::PictureInPictureWindow {
  public:
    AK_ALLOC_WITH_KMALLOC;

    ElarisPictureInPictureWindow(ElarisLadybirdView& handle, Gfx::IntSize video_size)
        : m_handle(&handle), m_screen(Elaris::PictureInPicturePanel::screen_size()),
          m_size(initial_size(video_size, m_screen)), m_link(std::make_shared<OwnerLink>()) {
        report_page_close_of(*m_handle->view);

        Elaris::PictureInPicturePanel::Handlers handlers;
        handlers.on_mouse = [link = m_link, this](ElarisLadybirdMouseEvent event) {
            post_to_owner(link, [this, event] { elaris_ladybird_mouse_event(m_handle, &event); });
        };
        handlers.on_resize = [link = m_link, this](Gfx::IntSize size) {
            post_to_owner(link, [this, size] { apply_panel_size(size); });
        };
        m_panel = Elaris::PictureInPicturePanel::create(m_size, AK::move(handlers));
        m_scale = m_panel->scale();
        m_handle->view->set_viewport(device_size(m_size), m_scale);
        m_panel->configure(m_size, video_size, minimum_size(video_size), maximum_size(video_size, m_screen));

        m_handle->view->enable_picture_in_picture_controls();
        m_handle->view->on_picture_in_picture_control_activated = [this](Compositing::PictureInPictureControl control) {
            // Going back to the tab leaves the video playing there, as Ladybird's Qt frontend does.
            if (on_close)
                on_close(control == Compositing::PictureInPictureControl::BackToTab ? VideoKeepsPlaying::Yes
                                                                                    : VideoKeepsPlaying::No);
        };
        m_handle->view->on_presented = [this] { present_frame(); };
    }

    ~ElarisPictureInPictureWindow() override {
        m_link->live = false;
        m_panel = nullptr;
        elaris_ladybird_destroy_view(m_handle);
    }

    Gfx::IntSize size() const override {
        return m_size;
    }
    String handle() const override {
        return m_handle->view->handle();
    }
    void hide() override {
        m_panel->hide();
    }

    void set_video_size(Gfx::IntSize video_size) override {
        auto size = size_for_video_size(m_size, video_size, m_screen);
        m_panel->configure(size, video_size, minimum_size(video_size), maximum_size(video_size, m_screen));
        apply_panel_size(size);
    }

  private:
    void apply_panel_size(Gfx::IntSize size) {
        if (size == m_size)
            return;
        m_size = size;
        m_handle->view->set_viewport(device_size(size), m_scale);
        if (on_resize)
            on_resize(size);
    }

    Web::DevicePixelSize device_size(Gfx::IntSize size) const {
        return Gfx::IntSize(static_cast<int>(size.width() * m_scale), static_cast<int>(size.height() * m_scale))
            .to_type<Web::DevicePixels>();
    }

    void present_frame() {
        ElarisLadybirdFrame frame{};
        if (elaris_ladybird_frame(m_handle, &frame) != 0)
            return;
        std::vector<uint8_t> pixels(static_cast<size_t>(frame.width) * static_cast<size_t>(frame.height) * 4);
        if (elaris_ladybird_copy_frame(m_handle, pixels.data(), pixels.size()) != 0)
            return;
        m_panel->show_frame(std::move(pixels), frame.width, frame.height);
    }

    ElarisLadybirdView* m_handle;
    Gfx::IntSize m_screen;
    Gfx::IntSize m_size;
    double m_scale{1};
    std::shared_ptr<OwnerLink> m_link;
    AK::OwnPtr<Elaris::PictureInPicturePanel> m_panel;
};

AK::OwnPtr<WebView::PictureInPictureWindow> ElarisApplication::create_picture_in_picture_window(
    WebView::WebContentPage& requesting_page, WebView::CanonicalTraversable& traversable, Gfx::IntSize video_size) {
    if (!host)
        return {};
    auto& owner = requesting_page.view();
    ElarisLadybirdView* handle = nullptr;
    if (create_view(host, 0, owner.session(), &handle, &traversable) != 0 || !handle)
        return {};
    handle->picture_in_picture = true;
    handle->view->set_owner(owner);
    return AK::make<ElarisPictureInPictureWindow>(*handle, video_size);
}
#else
AK::OwnPtr<WebView::PictureInPictureWindow>
ElarisApplication::create_picture_in_picture_window(WebView::WebContentPage&, WebView::CanonicalTraversable&,
                                                    Gfx::IntSize) {
    return {};
}
#endif

#include "extensions.inc"

Optional<WebView::ViewImplementation&> ElarisApplication::open_blank_new_tab(Web::HTML::ActivateTab activate_tab,
                                                                             WebView::ViewImplementation const* related,
                                                                             MayBePrivate may_be_private) const {
    if (!related && may_be_private == MayBePrivate::No) {
        if (auto* target = extension_target())
            related = target->view.ptr();
    }
    if (!host || !host->callback || !related ||
        (may_be_private == MayBePrivate::No && related->is_private() == WebView::IsPrivate::Yes))
        return {};
    auto source = std::find_if(host->views.begin(), host->views.end(), [&](auto const* candidate) {
        return candidate->view.ptr() == related &&
               (candidate->source_requested || (may_be_private == MayBePrivate::No && extension_session(*candidate)));
    });
    if (source == host->views.end() || !(*source)->id)
        return {};
    auto* handle = *source;
    bool from_source = std::exchange(handle->source_requested, false);
    ElarisLadybirdView* child{};
    if (create_view(host, 0, handle->view->session(), &child) != 0)
        return {};
    child->popup_source = handle;
    child->popup_request = ++handle->bridge->next_request;
    ElarisLadybirdEvent event{};
    event.kind = ELARIS_LADYBIRD_SOURCE_TAB;
    event.view_id = handle->id;
    event.request_id = child->popup_request;
    event.value = (from_source || activate_tab == Web::HTML::ActivateTab::Yes) ? 1 : 0;
    host->callback(host->context, &event);
    return *child->view;
}

extern "C" int32_t elaris_ladybird_adopt_popup(ElarisLadybird* bridge, uint64_t source, uint64_t request_id,
                                               uint64_t id, ElarisLadybirdView** out_view) {
    if (!bridge || !on_owner_thread(bridge) || !out_view || !id)
        return fail("invalid popup adoption");
    *out_view = nullptr;
    auto entry = std::find_if(bridge->views.begin(), bridge->views.end(), [&](auto const* candidate) {
        return candidate->popup_source && candidate->popup_source->id == source &&
               candidate->popup_request == request_id;
    });
    if (entry == bridge->views.end())
        return succeed();
    auto* popup = *entry;
    auto& session = popup->view->session();
    bool expired = session.retired() || &session != &popup->popup_source->view->session();
    expired = expired || bridge->clearing.contains(session.id());
    if (expired || popup->popup_closed) {
        elaris_ladybird_destroy_view(popup);
        return succeed();
    }
    popup->popup_source = nullptr;
    popup->id = id;
    s_application->send_extensions(*popup);
    if (popup->extension_owner.has_value()) {
        if (auto* panel = s_application->extension_popup_of_tab(*popup->extension_owner)) {
            auto size = panel->size();
            if (popup->extension_ready || size != WebView::ExtensionPopup::minimum_size)
                send_extension_size(*popup, size);
        }
    }
    auto& view = *popup->view;
    emit(popup, ELARIS_LADYBIRD_NAVIGATION_COMMITTED, to_utf8(view.url()));
    emit(popup, ELARIS_LADYBIRD_TITLE, to_utf8(view.title()));
    emit(popup, ELARIS_LADYBIRD_LOADING, {}, view.is_loading());
    emit(popup, ELARIS_LADYBIRD_FRAME);
    emit_permission_prompt(*popup);
    for (auto const& [indicator, key] : {std::pair{WebView::TabIndicator::UsingLocation, "location"},
                                         std::pair{WebView::TabIndicator::UsingMicrophone, "microphone"}})
        emit(popup, ELARIS_LADYBIRD_PERMISSION_USE, key, view.tab_indicator_visible(indicator));
    if (popup->web_fullscreen)
        emit(popup, ELARIS_LADYBIRD_WEB_FULLSCREEN, {}, 1);
    *out_view = popup;
    return succeed();
}

extern "C" int32_t elaris_ladybird_create_view(ElarisLadybird* bridge, uint64_t view_id,
                                               ElarisLadybirdView** out_view) {
    if (!bridge || !on_owner_thread(bridge) || !s_application)
        return fail("view creation requires a live engine on the owner thread");
    return create_view(bridge, view_id, WebView::Application::default_session(), out_view);
}

// Clears the data of one session: the engine's own when `session` is null. Another session's views and files are
// never touched.
static int32_t clear_session_data(ElarisLadybird* bridge, WebView::BrowsingSession* session, int64_t since_ms,
                                  int32_t flags, uint64_t request_id) {
    using Options = WebView::Application::ClearBrowsingDataOptions;
    auto selected = [flags](int32_t flag) { return flags & flag ? Options::Delete::Yes : Options::Delete::No; };
    Options options;
    if (since_ms >= 0)
        options.since = UnixDateTime::from_milliseconds_since_epoch(since_ms);
    options.delete_cached_files = selected(ELARIS_LADYBIRD_CLEAR_CACHE);
    options.delete_site_data = selected(ELARIS_LADYBIRD_CLEAR_SITE_DATA);
    options.delete_download_history = selected(ELARIS_LADYBIRD_CLEAR_DOWNLOAD_HISTORY);
    options.session = RefPtr<WebView::BrowsingSession>(session);
    auto report = [bridge, request_id](bool cleared) {
        if (!bridge->callback)
            return;
        ElarisLadybirdEvent event{};
        event.kind = ELARIS_LADYBIRD_BROWSING_DATA_CLEARED;
        event.request_id = request_id;
        event.value = cleared;
        bridge->callback(bridge->context, &event);
    };
    s_application->clear_browsing_data(options)
        ->when_resolved([report](Empty) { report(true); })
        .when_rejected([report](Error const&) { report(false); });
    return succeed();
}

extern "C" int32_t elaris_ladybird_clear_browsing_data(ElarisLadybird* bridge, int64_t since_ms, int32_t flags,
                                                       uint64_t request_id) {
    if (!bridge || !s_application || !on_owner_thread(bridge))
        return fail("clearing browsing data requires the bridge owner thread");
    return clear_session_data(bridge, nullptr, since_ms, flags, request_id);
}

// The site a process is listed under, as Ladybird's Task Manager names it: pages and request servers are isolated by
// site, so a site's hosts, such as www.example.com and example.com, share its registrable domain.
static String task_manager_site_label(URL::URL const& url) {
    if (url == URL::about_blank())
        return {};
    if (url.host().has_value()) {
        if (auto domain = url.host()->registrable_domain(); domain.has_value())
            return domain.release_value();
        if (auto host = url.serialized_host(); !host.is_empty())
            return MUST(String::from_utf8(host));
    }
    if (url.scheme() == "file"sv && !url.basename().is_empty())
        return MUST(String::from_byte_string(url.basename()));
    return MUST(String::formatted("{}:", url.scheme()));
}

static String task_manager_frame_name(URL::URL const& url) {
    if (url.host().has_value())
        return MUST(String::formatted("{}{}", url.host()->serialize(), url.serialize_path()));
    if (url.scheme() == "data"sv)
        return "data:"_string;
    return MUST(String::from_byte_string(url.serialize_for_display()));
}

static AK::JsonObject process_json(AK::HashMap<u64, uint64_t> const& view_ids,
                                   WebView::ProcessSnapshot const& process) {
    using WebView::ProcessType;
    AK::JsonObject object;
    object.set("id"sv, process.child_id);
    object.set("pid"sv, static_cast<i64>(process.pid));
    object.set("kind"sv, WebView::process_name_from_type(process.type));
    object.set("private"sv, process.is_private == WebView::IsPrivate::Yes);
    object.set("title"sv, process.title.has_value() ? AK::JsonValue{process.title->to_utf8()} : AK::JsonValue{});
    auto has_site =
        first_is_one_of(process.type, ProcessType::WebContent, ProcessType::RequestServer, ProcessType::ImageDecoder);
    object.set("site"sv,
               has_site && process.site_url.has_value() ? task_manager_site_label(*process.site_url) : String{});
    object.set("owner"sv,
               process.owner_child_id.has_value() ? AK::JsonValue{*process.owner_child_id} : AK::JsonValue{});
    object.set("cpu"sv, static_cast<double>(process.cpu_percent));
    object.set("memory"sv, process.memory_usage_bytes);
    object.set("spare"sv, process.type == ProcessType::WebContent && process.title == "(spare)"_utf16);
    AK::JsonArray tabs;
    for (auto const& tab : process.tabs) {
        AK::JsonObject entry;
        entry.set("view"sv, view_ids.get(tab.page.view_id).value_or(0));
        entry.set("title"sv, tab.title.to_utf8());
        MUST(tabs.append(move(entry)));
    }
    object.set("tabs"sv, move(tabs));
    AK::JsonArray frames;
    for (auto const& frame : process.frames) {
        AK::JsonObject entry;
        entry.set("name"sv, task_manager_frame_name(frame.url));
        entry.set("url"sv, MUST(String::from_byte_string(frame.url.serialize_for_display())));
        entry.set("sandboxed"sv, frame.is_sandboxed);
        MUST(frames.append(move(entry)));
    }
    object.set("frames"sv, move(frames));
    return object;
}

extern "C" int32_t elaris_ladybird_processes(ElarisLadybird* bridge, char** out_json) {
    if (!bridge || !s_application || !on_owner_thread(bridge) || !out_json)
        return fail("process snapshots require the bridge owner thread");
    AK::HashMap<u64, uint64_t> view_ids;
    for (auto const* handle : bridge->views)
        view_ids.ensure(handle->view->view_id(), [handle] { return handle->id; });
    AK::JsonArray processes;
    for (auto const& process : WebView::process_snapshots(WebView::Application::process_manager()))
        MUST(processes.append(process_json(view_ids, process)));
    *out_json = strdup(processes.serialized().to_byte_string().characters());
    return *out_json ? succeed() : fail("out of memory");
}

extern "C" int32_t elaris_ladybird_end_process(ElarisLadybird* bridge, uint64_t child_id) {
    if (!bridge || !s_application || !on_owner_thread(bridge))
        return fail("ending a process requires the bridge owner thread");
    if (!WebView::end_process(WebView::Application::process_manager(), child_id))
        return fail("the process could not be ended");
    return succeed();
}

extern "C" void elaris_ladybird_free_string(char* string) {
    free(string);
}

static Optional<Web::HTML::AutoplayPolicy> autoplay_policy(Optional<i32> value) {
    switch (value.value_or(-1)) {
    case 0:
        return Web::HTML::AutoplayPolicy::AllowAudioAndVideo;
    case 1:
        return Web::HTML::AutoplayPolicy::BlockAudio;
    case 2:
        return Web::HTML::AutoplayPolicy::BlockAudioAndVideo;
    default:
        return {};
    }
}

struct ParsedAutoplay {
    Web::HTML::AutoplayPolicy policy;
    OrderedHashMap<String, Web::HTML::AutoplayPolicy> sites;
};

static Optional<ParsedAutoplay> parse_autoplay_settings(int32_t default_policy, char const* json) {
    auto policy = autoplay_policy(default_policy);
    auto rows = JsonValue::from_string(AK::StringView{json, strlen(json)});
    if (!policy.has_value() || rows.is_error() || !rows.value().is_array())
        return {};
    OrderedHashMap<String, Web::HTML::AutoplayPolicy> sites;
    for (auto const& row : rows.value().as_array().values()) {
        if (!row.is_array() || row.as_array().size() != 2 || !row.as_array().at(0).is_string())
            return {};
        auto site_policy = autoplay_policy(row.as_array().at(1).get_i32());
        if (!site_policy.has_value())
            return {};
        sites.set(row.as_array().at(0).as_string(), *site_policy);
    }
    return ParsedAutoplay{*policy, AK::move(sites)};
}

extern "C" int32_t elaris_ladybird_set_autoplay(ElarisLadybird* bridge, int32_t default_policy, char const* json) {
    if (!bridge || !s_application || !on_owner_thread(bridge) || !json)
        return fail("autoplay settings require the bridge owner thread");
    auto parsed = parse_autoplay_settings(default_policy, json);
    if (!parsed.has_value())
        return fail("invalid autoplay settings");
    auto& settings = WebView::Application::settings();
    settings.remove_all_autoplay_site_filters();
    for (auto const& [site, site_policy] : parsed->sites)
        settings.add_autoplay_site_filter(site, site_policy);
    settings.set_autoplay_policy(parsed->policy);
    return succeed();
}

static Optional<AK::HashMap<AK::String, bool>> parse_force_dark_overrides(char const* json) {
    if (!json)
        return {};
    auto rows = JsonValue::from_string(AK::StringView{json, strlen(json)});
    if (rows.is_error() || !rows.value().is_array())
        return {};
    AK::HashMap<AK::String, bool> overrides;
    for (auto const& row : rows.value().as_array().values()) {
        if (!row.is_array() || row.as_array().size() != 2 || !row.as_array().at(0).is_string() ||
            !row.as_array().at(1).is_bool() || row.as_array().at(0).as_string().is_empty())
            return {};
        overrides.set(row.as_array().at(0).as_string(), row.as_array().at(1).as_bool());
    }
    return overrides;
}

extern "C" int32_t elaris_ladybird_set_force_dark(ElarisLadybird* bridge, int32_t enabled, char const* json) {
    if (!bridge || !s_application || !on_owner_thread(bridge) || !json)
        return fail("force dark requires the bridge owner thread");
    auto overrides = parse_force_dark_overrides(json);
    if (!overrides.has_value())
        return fail("invalid force-dark site overrides");
    auto& settings = WebView::Application::settings();
    auto content_settings = settings.content_settings();
    auto next_overrides = overrides.release_value();
    bool changed = content_settings.enable_force_dark != (enabled != 0) ||
                   content_settings.force_dark_per_host.size() != next_overrides.size();
    for (auto const& [host, value] : next_overrides) {
        if (content_settings.force_dark_per_host.get(host) != value)
            changed = true;
    }
    if (changed) {
        content_settings.enable_force_dark = enabled != 0;
        content_settings.force_dark_per_host = move(next_overrides);
        settings.set_content_settings(move(content_settings));
    }
    return succeed();
}

extern "C" int32_t elaris_ladybird_set_private_force_dark(ElarisLadybird* bridge, int32_t enabled, char const* json) {
    if (!bridge || !s_application || !on_owner_thread(bridge) || !json)
        return fail("private force dark requires the bridge owner thread");
    auto overrides = parse_force_dark_overrides(json);
    if (!overrides.has_value())
        return fail("invalid private force-dark site overrides");
    bridge->private_force_dark_overrides = overrides.release_value();
    for (auto* handle : bridge->views) {
        if (handle->view->is_private() == WebView::IsPrivate::Yes)
            handle->view->set_private_force_dark_settings(enabled != 0, bridge->private_force_dark_overrides);
    }
    return succeed();
}

extern "C" int32_t elaris_ladybird_set_content_blocking(ElarisLadybird* bridge, int32_t enabled, char const* json) {
    if (!bridge || !s_application || !on_owner_thread(bridge) || !json)
        return fail("content blocking requires the bridge owner thread");
    auto rows = JsonValue::from_string(AK::StringView{json, strlen(json)});
    if (rows.is_error() || !rows.value().is_array())
        return fail("invalid content blocker lists");
    HashTable<String> selected;
    for (auto const& row : rows.value().as_array().values()) {
        if (!row.is_string())
            return fail("invalid content blocker list identifier");
        selected.set(row.as_string());
    }

    auto& settings = WebView::Application::settings();
    bool enabling_list = false;
    for (auto const& list : Vector<WebView::ContentBlockerList>(settings.content_blocker_lists())) {
        if (!list.built_in)
            continue;
        auto should_enable = selected.contains(list.identifier);
        enabling_list = enabling_list || (should_enable && !list.enabled);
        if (should_enable != list.enabled)
            settings.set_content_blocker_list_enabled(list.identifier, should_enable);
    }

    // Engine downloads lists only when filter list updates turn on, or on its daily check. Turning them off first makes
    // turning them back on fetch the list that was just enabled.
    bool updating = enabled != 0;
    if (updating && enabling_list && settings.filter_list_updates_enabled())
        settings.set_filter_list_updates_enabled(false);
    settings.set_content_blocker_enabled(updating);
    settings.set_filter_list_updates_enabled(updating);
    if (updating) {
        for (auto const& list : Vector<WebView::ContentBlockerList>(settings.content_blocker_lists())) {
            if (list.enabled)
                s_application->request_content_blocker_list_download(list.identifier);
        }
    }
    return succeed();
}

extern "C" int32_t elaris_ladybird_add_content_blocker_subscription(ElarisLadybird* bridge, char const* raw_url) {
    if (!bridge || !s_application || !on_owner_thread(bridge) || !raw_url)
        return fail("content blocker subscriptions require the bridge owner thread");
    auto url_string = String::from_utf8(StringView{raw_url, strlen(raw_url)});
    if (url_string.is_error())
        return fail("filter subscription URL is not valid UTF-8");
    auto url = URL::Parser::basic_parse(url_string.value());
    if (!url.has_value() || !url->scheme().is_one_of("http"sv, "https"sv))
        return fail("filter subscriptions must use HTTP or HTTPS");

    auto& settings = WebView::Application::settings();
    for (auto const& list : settings.content_blocker_lists()) {
        if (!list.built_in && list.url == url)
            return succeed();
    }
    auto identifier = settings.add_content_blocker_list(url->serialize(), url);
    s_application->request_content_blocker_list_download(identifier);
    return succeed();
}

extern "C" int32_t elaris_ladybird_content_blocker_lists(ElarisLadybird* bridge, char** out_json) {
    if (!bridge || !s_application || !on_owner_thread(bridge) || !out_json)
        return fail("content blocker lists require the bridge owner thread");

    AK::JsonArray lists;
    for (auto const& list : WebView::Application::settings().content_blocker_lists()) {
        if (list.built_in)
            continue;
        AK::JsonObject item;
        item.set("identifier"sv, list.identifier);
        item.set("name"sv, list.name);
        if (list.url.has_value())
            item.set("url"sv, list.url->serialize());
        MUST(lists.append(move(item)));
    }
    *out_json = strdup(lists.serialized().to_byte_string().characters());
    return *out_json ? succeed() : fail("out of memory");
}

extern "C" int32_t elaris_ladybird_remove_content_blocker_list(ElarisLadybird* bridge, char const* raw_identifier) {
    if (!bridge || !s_application || !on_owner_thread(bridge) || !raw_identifier)
        return fail("removing a content blocker list requires the bridge owner thread");
    auto identifier = String::from_utf8(StringView{raw_identifier, strlen(raw_identifier)});
    if (identifier.is_error() || identifier.value().is_empty())
        return fail("content blocker list identifier must be valid UTF-8");

    auto& settings = WebView::Application::settings();
    auto list = settings.content_blocker_list(identifier.value());
    if (!list.has_value() || list->built_in)
        return fail("custom content blocker list was not found");
    if (!settings.remove_content_blocker_list(identifier.value()))
        return fail("custom content blocker list could not be removed");

    auto path = LexicalPath::join(WebView::Application::profile().paths().data,
                                  ByteString::formatted("ContentBlocking/Lists/{}.txt", identifier.value()))
                    .string();
    (void)FileSystem::remove(path, FileSystem::RecursionMode::Disallowed);
    return succeed();
}

extern "C" int32_t elaris_ladybird_import_content_blocker_list(ElarisLadybird* bridge, char const* raw_name,
                                                               char const* raw_contents) {
    if (!bridge || !s_application || !on_owner_thread(bridge) || !raw_name || !raw_contents)
        return fail("content blocker imports require the bridge owner thread");
    auto name = String::from_utf8(StringView{raw_name, strlen(raw_name)});
    auto contents = String::from_utf8(StringView{raw_contents, strlen(raw_contents)});
    if (name.is_error() || name.value().is_empty() || contents.is_error())
        return fail("filter list name and contents must be valid UTF-8");
    auto result = s_application->import_local_content_blocker_list(name.release_value(), contents.release_value());
    if (result.is_error())
        return fail("Ladybird could not import the filter list");
    return succeed();
}

extern "C" int32_t elaris_ladybird_set_custom_content_blocker_filters(ElarisLadybird* bridge, char const* raw_filters) {
    if (!bridge || !s_application || !on_owner_thread(bridge) || !raw_filters)
        return fail("custom content filters require the bridge owner thread");
    auto filters = String::from_utf8(StringView{raw_filters, strlen(raw_filters)});
    if (filters.is_error() || filters.value().bytes().size() > 4 * MiB)
        return fail("custom content filters must be valid UTF-8 and no larger than 4 MiB");
    WebView::Application::settings().set_custom_content_blocker_filters(filters.release_value());
    return succeed();
}

static std::set<uint64_t> network_children(WebView::BrowsingSession& session) {
    std::set<uint64_t> children;
    // Retiring disconnects IPC before the child necessarily closes its cache files.
    WebView::Application::process_manager().for_each_process([&](WebView::Process& process) {
        if (process.type() != WebView::ProcessType::RequestServer)
            return;
        auto client = process.client<Requests::RequestControlClient>();
        WebView::Application::request_server_manager().for_each_instance([&](auto& instance) {
            if (&instance.session() == &session && &instance.control_client() == client.ptr())
                children.insert(process.child_id());
            return IterationDecision::Continue;
        });
    });
    return children;
}

static bool children_running(std::set<uint64_t> const& children) {
    bool running = false;
    WebView::Application::process_manager().for_each_process(
        [&](WebView::Process& process) { running |= children.contains(process.child_id()); });
    return running;
}

static std::filesystem::path private_downloads_root() {
    return std::filesystem::path(WebView::Application::profile().paths().cache.characters()) / "PrivateDownloads";
}

// Gives the live private generation a directory for partial downloads, or fails closed.
static bool open_private_downloads(ElarisLadybird& bridge) {
    if (bridge.private_downloads)
        return true;
    auto downloads = std::make_unique<Elaris::PrivateDownloads>();
    if (!downloads->create(private_downloads_root()))
        return false;
    s_application->file_downloader().set_private_temporary_directory(downloads->path().c_str());
    bridge.private_downloads = std::move(downloads);
    return true;
}

static bool close_private_downloads(ElarisLadybird& bridge) {
    if (bridge.private_downloads && !bridge.private_downloads->remove(private_downloads_root()))
        return false;
    s_application->file_downloader().set_private_temporary_directory({});
    bridge.private_downloads.reset();
    return true;
}

extern "C" int32_t elaris_ladybird_create_private_view(ElarisLadybird* bridge, uint64_t view_id,
                                                       ElarisLadybirdView** out_view) {
    if (!bridge || !on_owner_thread(bridge) || !s_application)
        return fail("view creation requires a live engine on the owner thread");
    if (out_view)
        *out_view = nullptr;
    if (bridge->resetting_private)
        return fail("previous private session is still draining");
    if (!open_private_downloads(*bridge))
        return fail("cannot create the private download directory");
    auto session = WebView::Application::session_for_new_view(WebView::IsPrivate::Yes);
    bridge->private_generation = session->make_weak_ptr();
    return create_view(bridge, view_id, *session, out_view);
}

extern "C" int32_t elaris_ladybird_reset_private_session(ElarisLadybird* bridge) {
    if (!bridge || !s_application || !on_owner_thread(bridge))
        return fail("private session reset requires the bridge owner thread");
    for (auto const* handle : bridge->views) {
        if (handle->view->is_private() == WebView::IsPrivate::Yes)
            return fail("close all private views before resetting the session");
    }
    if (!bridge->resetting_private) {
        bridge->resetting_private = true;
        if (auto session = bridge->private_generation.strong_ref())
            bridge->retiring_private_children = network_children(*session);
        s_application->reset_private_browsing_session();
        forget_retired_tabs();
        bridge->private_force_dark_overrides.clear();
        bridge->private_blocked.reset();
        return 1;
    }
    if (bridge->private_generation || children_running(bridge->retiring_private_children))
        return 1;
    // Every private download was cancelled with the generation. A leftover file keeps the reset open.
    if (!close_private_downloads(*bridge))
        return fail("cannot remove the private download directory");
    bridge->retiring_private_children.clear();
    bridge->resetting_private = false;
    return succeed();
}

static std::filesystem::path clear_marker(std::filesystem::path const& root, ClearCategory category) {
    return root / (category == ClearCategory::SiteData ? "ClearSiteData.pending" : "ClearHttpCache.pending");
}

static int32_t open_persistent_session(ElarisLadybird* bridge, AK::ByteString const& data, AK::ByteString const& cache,
                                       uint64_t* id) {
    for (auto const& item : bridge->sessions) {
        if (item.second->cache_root() == cache)
            return fail("session root is already active");
    }
    auto roots = std::make_unique<Elaris::SessionRoots>();
    if (!roots->data.acquire(data.characters()) || !roots->cache.acquire(cache.characters()))
        return fail("unsafe or busy session root");
    std::optional<ElarisLadybird::PendingClear> pending;
    for (auto category : {ClearCategory::SiteData, ClearCategory::HttpCache}) {
        auto marker = clear_marker(data.characters(), category);
        struct stat info{};
        if (!::fstatat(roots->data.fd(), marker.filename().c_str(), &info, AT_SYMLINK_NOFOLLOW)) {
            if (pending || !S_ISDIR(info.st_mode))
                return fail("invalid clear marker");
            pending.emplace(marker, category);
        } else if (errno != ENOENT)
            return fail("cannot inspect clear marker");
    }
    auto result = WebView::BrowsingSession::create_persistent(data, cache);
    if (result.is_error() || !roots->valid())
        return fail("cannot open session stores");
    auto session = result.release_value();
    WebView::Application::the().observe_session_permissions(*session);
    *id = session->id();
    // Network children reopen the cache by path, so none may start once the roots are replaced.
    session->storage_guard = [bridge, key = *id] {
        auto roots = bridge->roots.find(key);
        return roots != bridge->roots.end() && roots->second->valid();
    };
    bridge->roots.emplace(*id, std::move(roots));
    bridge->sessions.emplace(*id, AK::move(session));
    // Never the engine's own force-dark setting, which belongs to another profile.
    bridge->session_force_dark[*id] = {};
    if (pending)
        bridge->clearing.emplace(*id, std::move(*pending));
    bridge->session_downloads.emplace(
        *id, std::make_unique<ElarisDownloadObserver>(*bridge, bridge->sessions.at(*id)->file_downloader(), *id));
    return succeed();
}

// A profile owns its own directories, so the host names both roots. The same trust rules apply:
// every ancestor must belong to this user, and a root that is busy or replaced is refused.
extern "C" int32_t elaris_ladybird_open_session_at(ElarisLadybird* bridge, char const* data, char const* cache,
                                                   uint64_t* id) {
    if (!bridge || !on_owner_thread(bridge) || !id || !data || !cache || data[0] != '/' || cache[0] != '/')
        return fail("invalid session request");
    return open_persistent_session(bridge, AK::ByteString(data), AK::ByteString(cache), id);
}

extern "C" int32_t elaris_ladybird_session_view(ElarisLadybird* bridge, uint64_t id, uint64_t tab,
                                                ElarisLadybirdView** out) {
    if (out)
        *out = nullptr;
    if (!bridge || !on_owner_thread(bridge) || !bridge->sessions.contains(id))
        return fail("unknown session");
    return create_view(bridge, tab, *bridge->sessions.at(id), out);
}

extern "C" int32_t elaris_ladybird_cancel_session_download(ElarisLadybird* bridge, uint64_t session_id,
                                                           uint64_t download_id) {
    if (!bridge || !on_owner_thread(bridge) || !bridge->sessions.contains(session_id))
        return fail("unknown download session");
    auto& session = *bridge->sessions.at(session_id);
    if (session.retired() || !session.file_downloader().download(download_id).has_value())
        return fail("unknown download");
    session.file_downloader().cancel_download(download_id);
    return succeed();
}

// The session a host-started download runs in: open, not retired, and not waiting on a clear.
static WebView::BrowsingSession* active_download_session(ElarisLadybird* bridge, uint64_t id) {
    if (!bridge || !on_owner_thread(bridge) || !bridge->sessions.contains(id) || bridge->clearing.contains(id))
        return nullptr;
    auto& session = *bridge->sessions.at(id);
    return session.retired() ? nullptr : &session;
}

static bool http_url(char const* input, URL::URL& out) {
    if (!input)
        return false;
    auto parsed = URL::Parser::basic_parse(AK::StringView(input, std::char_traits<char>::length(input)));
    if (!parsed.has_value() || !parsed->scheme().is_one_of("http"sv, "https"sv))
        return false;
    out = parsed.release_value();
    return true;
}

// A transfer in this session's own network state and downloader, so its cookies and its record stay with the
// session. The host names the directory; an empty one is the platform Downloads directory, never another profile's
// override.
extern "C" int32_t elaris_ladybird_session_start_download(ElarisLadybird* bridge, uint64_t session_id,
                                                          char const* input_url, char const* suggested_filename,
                                                          char const* directory, uint64_t* out_download_id) {
    if (out_download_id)
        *out_download_id = 0;
    auto* session = active_download_session(bridge, session_id);
    URL::URL url{};
    if (!session || !out_download_id || !http_url(input_url, url))
        return fail("invalid session download request");
    auto filename = suggested_filename && suggested_filename[0] ? AK::ByteString{suggested_filename} : url.basename();
    if (filename.is_empty())
        filename = AK::ByteString{"download"};
    auto destination =
        directory && directory[0]
            ? unique_download_path(AK::ByteString{directory}, Web::sanitize_suggested_download_filename(filename))
            : WebView::Application::the().WebView::Application::default_path_for_downloaded_file(filename);
    if (destination.is_error())
        return fail("could not select a destination for the download");
    *out_download_id = session->file_downloader().download_file(
        WebView::IsPrivate::No, url, destination.release_value(), WebView::FileDownloader::MayReplaceDestination::No);
    return succeed();
}

extern "C" int32_t elaris_ladybird_session_start_download_to(ElarisLadybird* bridge, uint64_t session_id,
                                                             char const* input_url, char const* destination,
                                                             uint64_t* out_download_id) {
    if (out_download_id)
        *out_download_id = 0;
    auto* session = active_download_session(bridge, session_id);
    URL::URL url{};
    if (!session || !out_download_id || !destination || !destination[0] || !http_url(input_url, url))
        return fail("invalid session download request");
    *out_download_id = session->file_downloader().download_file(
        WebView::IsPrivate::No, url, AK::LexicalPath{destination}, WebView::FileDownloader::MayReplaceDestination::Yes);
    return succeed();
}

extern "C" int32_t elaris_ladybird_pause_session_download(ElarisLadybird* bridge, uint64_t session_id,
                                                          uint64_t download_id, int32_t pause) {
    auto* session = active_download_session(bridge, session_id);
    if (!session || !session->file_downloader().download(download_id).has_value())
        return fail("unknown download");
    if (pause)
        session->file_downloader().pause_download(download_id);
    else
        session->file_downloader().resume_download(download_id);
    return succeed();
}

extern "C" int32_t elaris_ladybird_close_session(ElarisLadybird* bridge, uint64_t id) {
    if (!bridge || !on_owner_thread(bridge) || !bridge->sessions.contains(id))
        return fail("unknown session");
    if (bridge->clearing.contains(id))
        return fail("clear pending");
    for (auto* handle : bridge->views) {
        if (handle->view->session().id() == id)
            return fail("session still has views");
    }
    auto& session = *bridge->sessions.at(id);
    if (session.file_downloader().has_active_downloads() || !session.pending_download_fetches.is_empty())
        return fail("session still owns downloads");
    if (!session.retired()) {
        bridge->closing_children.emplace(id, network_children(session));
        WebView::Application::request_server_manager().retire_session(session);
        forget_retired_tabs();
    }
    // CookieJar and HSTSStore commit pending writes in their destructors.
    // Let the event loop drain content and worker clients before acknowledging close.
    auto children = bridge->closing_children.find(id);
    if (children == bridge->closing_children.end())
        return fail("missing session retirement state");
    if (session.ref_count() != 1 || children_running(children->second))
        return 1;
    bridge->closing_children.erase(children);
    bridge->session_downloads.erase(id);
    bridge->session_blocked.erase(id);
    bridge->session_force_dark.erase(id);
    bridge->sessions.erase(id);
    bridge->roots.erase(id);
    return succeed();
}

static bool parse_permission_names(char const* json, std::set<Web::Permissions::PermissionName>& names) {
    auto data = JsonValue::from_string(AK::StringView{json, strlen(json)});
    if (data.is_error() || !data.value().is_array())
        return false;
    for (auto const& item : data.value().as_array().values()) {
        if (!item.is_string())
            return false;
        auto key = item.as_string().to_byte_string();
        auto name = permission_name({key.characters(), key.length()});
        if (!name.has_value())
            return false;
        names.insert(*name);
    }
    return true;
}

// The permissions a profile blocks by default, for one native session, or the private session when `id` is 0.
// A session opened for a profile blocks every prompt until its profile's policy arrives.
extern "C" int32_t elaris_ladybird_set_session_permission_defaults(ElarisLadybird* bridge, uint64_t id,
                                                                   char const* json) {
    if (!bridge || !on_owner_thread(bridge) || !json || (id && !bridge->sessions.contains(id)))
        return fail("unknown session");
    std::set<Web::Permissions::PermissionName> names;
    if (!parse_permission_names(json, names))
        return fail("invalid permission list");
    if (id)
        bridge->session_blocked[id] = AK::move(names);
    else
        bridge->private_blocked = AK::move(names);
    return succeed();
}

extern "C" int32_t elaris_ladybird_set_session_site_permission(ElarisLadybird* bridge, uint64_t id, char const* site,
                                                               char const* key, int32_t choice) {
    if (!bridge || !on_owner_thread(bridge) || !site || !key || choice < 0 || choice > 2 ||
        !bridge->sessions.contains(id))
        return fail("invalid site permission");
    auto name = permission_name(AK::StringView{key, strlen(key)});
    auto url = URL::Parser::basic_parse(AK::StringView{site, strlen(site)});
    if (name.has_value() && url.has_value() && (url->scheme() == "http"sv || url->scheme() == "https"sv))
        bridge->sessions.at(id)->permission_manager->set_decision(*name, url->origin(), permission_choice(choice));
    return succeed();
}

// Force dark for one native session: the views it has now and the ones it opens later.
extern "C" int32_t elaris_ladybird_set_session_force_dark(ElarisLadybird* bridge, uint64_t id, int32_t enabled,
                                                          char const* json) {
    if (!bridge || !on_owner_thread(bridge) || !bridge->sessions.contains(id))
        return fail("unknown session");
    auto overrides = parse_force_dark_overrides(json);
    if (!overrides.has_value())
        return fail("invalid force-dark site overrides");
    bridge->session_force_dark[id] = {enabled != 0, *overrides};
    for (auto* handle : bridge->views) {
        if (handle->view->session().id() == id)
            handle->view->set_force_dark_settings(enabled != 0, *overrides);
    }
    return succeed();
}

// Autoplay for one native session. The settings are the session's own, so no other session or the engine follows them.
extern "C" int32_t elaris_ladybird_set_session_autoplay(ElarisLadybird* bridge, uint64_t id, int32_t default_policy,
                                                        char const* json) {
    if (!bridge || !on_owner_thread(bridge) || !json || !bridge->sessions.contains(id))
        return fail("unknown session");
    auto settings = parse_autoplay_settings(default_policy, json);
    if (!settings.has_value())
        return fail("invalid autoplay settings");
    auto& session = *bridge->sessions.at(id);
    session.autoplay_settings = WebView::BrowsingSession::AutoplaySettings{settings->policy, AK::move(settings->sites)};
    WebView::Application::the().apply_session_policies(session);
    return succeed();
}

// Content blocking for one native session: whether it is on and the sites it is off for. The filter lists are the
// engine's, shared by every session.
extern "C" int32_t elaris_ladybird_set_session_content_blocking(ElarisLadybird* bridge, uint64_t id, int32_t enabled,
                                                                char const* json) {
    if (!bridge || !on_owner_thread(bridge) || !json || !bridge->sessions.contains(id))
        return fail("unknown session");
    auto rows = JsonValue::from_string(AK::StringView{json, strlen(json)});
    if (rows.is_error() || !rows.value().is_array())
        return fail("invalid content blocking sites");
    WebView::BrowsingSession::ContentBlockingPolicy policy{enabled != 0, {}};
    for (auto const& row : rows.value().as_array().values()) {
        auto host = row.is_string() ? Web::canonical_content_blocking_host(row.as_string()) : Optional<String>{};
        if (!host.has_value())
            return fail("invalid content blocking site");
        policy.disabled_sites.set(host.release_value());
    }
    auto& session = *bridge->sessions.at(id);
    session.content_blocking_policy = AK::move(policy);
    WebView::Application::the().apply_session_policies(session);
    return succeed();
}

// Clears a native session's data while its views stay open. Other sessions are untouched.
extern "C" int32_t elaris_ladybird_clear_session_data(ElarisLadybird* bridge, uint64_t id, int64_t since_ms,
                                                      int32_t flags, uint64_t request_id) {
    if (!bridge || !s_application || !on_owner_thread(bridge) || !bridge->sessions.contains(id))
        return fail("unknown session");
    auto& session = *bridge->sessions.at(id);
    if (session.retired() || bridge->clearing.contains(id))
        return fail("session is being cleared");
    return clear_session_data(bridge, &session, since_ms, flags, request_id);
}

#ifdef ELARIS_BUILD_SMOKE_TESTS
extern "C" int32_t elaris_ladybird_test_create_private_view(ElarisLadybird* bridge, uint64_t view_id,
                                                            ElarisLadybirdView** out_view) {
    return elaris_ladybird_create_private_view(bridge, view_id, out_view);
}

extern "C" int32_t elaris_ladybird_test_open_session(ElarisLadybird* bridge, uint64_t key, uint64_t* id) {
    if (!bridge || !on_owner_thread(bridge) || !id || !key)
        return fail("invalid session request");
    auto const& paths = WebView::Application::profile().paths();
    auto name = AK::ByteString::formatted("Identity-{}", key);
    auto data = AK::LexicalPath::join(paths.data, name).string();
    auto cache = AK::LexicalPath::join(paths.cache, name).string();
    return open_persistent_session(bridge, data, cache, id);
}

// Exercise the real stores without installing a trusted TLS certificate on the host.
extern "C" bool elaris_ladybird_test_session_stores(ElarisLadybirdView* handle, unsigned value, bool seed) {
    if (!handle || !on_owner_thread(handle->bridge) || value > 2 || (seed && !value))
        return false;
    auto& session = handle->view->session();
    if (!handle->bridge->sessions.contains(session.id()) || session.retired())
        return false;
    auto url = URL::Parser::basic_parse("https://widget.example/"sv).release_value();
    auto context = [](StringView top) {
        return Optional<HTTP::Cookie::PartitionContext>{{Utf16String::from_utf8(top), false}};
    };
    auto partition = context("https://first.example"sv);
    auto other = context("https://second.example"sv);
    auto& jar = *session.cookie_jar;
    auto& hsts = *session.hsts_store;
    auto source = HTTP::Cookie::Source::Http;
    auto same_site = HTTP::Cookie::SameSiteContext::same_site();
    if (seed) {
        HTTP::Cookie::ParsedCookie cookie{
            .name = "embedded"_string,
            .value = value == 1 ? "alpha"_string : "beta"_string,
            .expiry_time_from_max_age_attribute = UnixDateTime::now() + AK::Duration::from_seconds(3600),
            .path = "/"_string,
            .secure_attribute_present = true,
        };
        jar.set_cookie(url, cookie, source, partition, same_site);
        hsts.store_policy("widget.example"_string,
                          {.max_age = AK::Duration::from_seconds(3600), .include_sub_domains = value == 1});
    }
    auto expected = !value ? String{} : value == 1 ? "embedded=alpha"_string : "embedded=beta"_string;
    return jar.get_cookie(url, source, partition, same_site) == expected &&
           jar.get_cookie(url, source, other, same_site).is_empty() &&
           hsts.is_known_hsts_host("widget.example"sv) == (value != 0) &&
           hsts.is_known_hsts_host("child.widget.example"sv) == (value == 1);
}

extern "C" int32_t elaris_ladybird_test_pause_transfer(ElarisLadybirdView* handle, bool pause, uint64_t* id) {
    if (!handle || !id || !on_owner_thread(handle->bridge))
        return fail("invalid transfer probe");
    auto& session = handle->view->session();
    if (session.retired() || !handle->bridge->sessions.contains(session.id()) ||
        handle->bridge->clearing.contains(session.id()))
        return fail("inactive transfer session");
    auto& downloader = session.file_downloader();
    using Status = WebView::FileDownloader::DownloadStatus;
    for (auto const& item : downloader.downloads()) {
        if (!item.can_resume || item.status != (pause ? Status::InProgress : Status::Paused))
            continue;
        *id = item.id;
        if (pause)
            downloader.pause_download(*id);
        else
            downloader.resume_download(*id);
        return succeed();
    }
    return fail("no matching resumable transfer");
}

// Only inspect closed stores. A query error or a surviving row leaves the identity fenced.
static bool empty_store(std::filesystem::path const& path, char const* query) {
    sqlite3* db{};
    int rc = sqlite3_open_v2(path.c_str(), &db, SQLITE_OPEN_READONLY, nullptr);
    sqlite3_stmt* statement{};
    bool empty = rc == SQLITE_OK && sqlite3_prepare_v2(db, query, -1, &statement, nullptr) == SQLITE_OK &&
                 sqlite3_step(statement) == SQLITE_DONE;
    sqlite3_finalize(statement);
    sqlite3_close(db);
    return empty;
}

// Where the session's own data lives: the root it was opened in, which belongs to its profile and is not the
// application's. A probe must never look at the default profile's directory in its place.
static std::filesystem::path session_data_root(ElarisLadybird* bridge, uint64_t id) {
    return bridge->roots.at(id)->data.path();
}

extern "C" int32_t elaris_ladybird_test_session_data_root(ElarisLadybird* bridge, uint64_t id, char* out,
                                                          size_t capacity) {
    if (!bridge || !on_owner_thread(bridge) || !out || !bridge->sessions.contains(id) || !bridge->roots.contains(id))
        return fail("unknown session");
    auto path = session_data_root(bridge, id).string();
    if (path.size() + 1 > capacity)
        return fail("path does not fit");
    std::memcpy(out, path.c_str(), path.size() + 1);
    return succeed();
}

// Ends the process in the middle of a write transaction on the session's own database: an open transaction whose
// pages no longer fit the page cache, so some of them are already in the journal or log, and no commit. Nothing runs
// after it, which is what a crash or power cut leaves behind. Never returns.
extern "C" int32_t elaris_ladybird_test_crash_in_session_write(ElarisLadybird* bridge, uint64_t id, int exit_code) {
    if (!bridge || !on_owner_thread(bridge) || !bridge->sessions.contains(id))
        return fail("unknown session");
    auto path = session_data_root(bridge, id) / "Ladybird.db";
    sqlite3* db{};
    if (sqlite3_open_v2(path.c_str(), &db, SQLITE_OPEN_READWRITE, nullptr) != SQLITE_OK)
        return fail("cannot open the session database");
    sqlite3_busy_timeout(db, 2000);
    bool started =
        sqlite3_exec(db, "PRAGMA cache_size=8", nullptr, nullptr, nullptr) == SQLITE_OK &&
        sqlite3_exec(db, "BEGIN IMMEDIATE", nullptr, nullptr, nullptr) == SQLITE_OK &&
        sqlite3_exec(db, "CREATE TABLE elaris_crash_probe (value BLOB)", nullptr, nullptr, nullptr) == SQLITE_OK;
    for (int row = 0; started && row < 4096; ++row)
        started = sqlite3_exec(db, "INSERT INTO elaris_crash_probe VALUES (zeroblob(4096))", nullptr, nullptr,
                               nullptr) == SQLITE_OK;
    if (!started)
        return fail("cannot start the interrupted write");
    ::_exit(exit_code);
}

// Whether the session's database opens, passes SQLite's integrity check and shows nothing of an interrupted write.
extern "C" int32_t elaris_ladybird_test_session_database_intact(ElarisLadybird* bridge, uint64_t id) {
    if (!bridge || !on_owner_thread(bridge) || !bridge->sessions.contains(id))
        return fail("unknown session");
    auto path = session_data_root(bridge, id) / "Ladybird.db";
    sqlite3* db{};
    if (sqlite3_open_v2(path.c_str(), &db, SQLITE_OPEN_READONLY, nullptr) != SQLITE_OK) {
        sqlite3_close(db);
        return fail("cannot open the session database");
    }
    auto text = [&](char const* query) {
        sqlite3_stmt* statement{};
        std::string value = "<error>";
        if (sqlite3_prepare_v2(db, query, -1, &statement, nullptr) == SQLITE_OK &&
            sqlite3_step(statement) == SQLITE_ROW) {
            auto const* column = sqlite3_column_text(statement, 0);
            value = column ? reinterpret_cast<char const*>(column) : "";
        }
        sqlite3_finalize(statement);
        return value;
    };
    bool intact = text("PRAGMA integrity_check") == "ok" &&
                  text("SELECT count(*) FROM sqlite_master WHERE name = 'elaris_crash_probe'") == "0";
    sqlite3_close(db);
    return intact ? succeed() : fail("session database is damaged or kept an interrupted write");
}

// Pending (1) requires the caller to drop this identity's views and pump. Completion consumes the ID.
extern "C" int32_t elaris_ladybird_test_clear_session(ElarisLadybird* bridge, uint64_t id, ClearCategory category) {
    namespace fs = std::filesystem;
    if (!bridge || !on_owner_thread(bridge) || !bridge->sessions.contains(id))
        return fail("unknown session");
    auto& session = *bridge->sessions.at(id);
    if (category != ClearCategory::HttpCache && category != ClearCategory::SiteData)
        return fail("unknown clear category");
    if (session.file_downloader().has_active_downloads() || !session.pending_download_fetches.is_empty())
        return fail("clear blocked by downloads");
    auto& roots = *bridge->roots.at(id);
    if (!bridge->clearing.contains(id)) {
        auto root = roots.data.path();
        auto marker = clear_marker(root, category);
        if (session.retired() || !roots.valid() || ::mkdirat(roots.data.fd(), marker.filename().c_str(), 0700))
            return fail("cannot fence session");
        bridge->clearing.emplace(id, ElarisLadybird::PendingClear{marker, category});
    }
    auto& pending = bridge->clearing.at(id);
    if (pending.category != category)
        return fail("another category is pending");
    for (auto* handle : bridge->views) {
        if (handle->view->session().id() == id)
            return 1;
    }
    if (!session.retired()) {
        pending.children = network_children(session);
        WebView::Application::request_server_manager().retire_session(session);
        forget_retired_tabs();
    }
    if (children_running(pending.children) || session.ref_count() != 1)
        return 1;
    if (!roots.valid())
        return fail("session root changed during clear");
    if (category == ClearCategory::SiteData)
        session.clear_site_data_since(UnixDateTime::from_seconds_since_epoch(0));
    bridge->session_downloads.erase(id);
    bridge->sessions.erase(id);
    auto marker = pending.marker;
    bridge->clearing.erase(id);
    auto ownership = bridge->roots.extract(id);
    if (category == ClearCategory::HttpCache) {
        if (!roots.data.valid() || !roots.cache.clear_cache())
            return fail("HTTP cache clear incomplete");
        if (!roots.valid() || ::unlinkat(roots.data.fd(), marker.filename().c_str(), AT_REMOVEDIR))
            return fail("cannot commit HTTP cache clear");
        return succeed();
    }
    auto root = marker.parent_path();
    if (!roots.valid() ||
        !empty_store(root / "Ladybird.db",
                     "SELECT 1 FROM Cookies UNION ALL SELECT 1 FROM WebStorage "
                     "UNION ALL SELECT 1 FROM HSTSPolicies UNION ALL SELECT 1 FROM IndexedDBDatabases "
                     "UNION ALL SELECT 1 FROM IndexedDBRecords LIMIT 1"))
        return fail("site database clear incomplete");
    if (!empty_store(root / "FileSystem/Index.db", "SELECT 1 FROM FileSystemEntries LIMIT 1"))
        return fail("file system index clear incomplete");
    std::error_code ec;
    if (!fs::is_empty(root / "FileSystem/files", ec) || ec)
        return fail("file system contents clear incomplete");
    if (!roots.valid() || ::unlinkat(roots.data.fd(), marker.filename().c_str(), AT_REMOVEDIR))
        return fail("cannot commit site data clear");
    return succeed();
}

extern "C" int32_t elaris_ladybird_test_drop_storage_guard(ElarisLadybird* bridge, uint64_t id) {
    if (!bridge || !on_owner_thread(bridge) || !bridge->sessions.contains(id))
        return fail("unknown session");
    bridge->sessions.at(id)->storage_guard = {};
    return succeed();
}

// Whether blocking is on for this view's session, and how many sites it is off for, as its pages were last told.
extern "C" int32_t elaris_ladybird_test_view_content_blocking(ElarisLadybirdView* handle, int32_t* enabled,
                                                              uint64_t* sites) {
    if (!handle || !enabled || !sites || !on_owner_thread(handle->bridge))
        return fail("invalid content blocking probe");
    auto& session = handle->view->session();
    *enabled = WebView::Application::the().content_blocking_enabled_for(session);
    *sites = session.content_blocking_policy.has_value() ? session.content_blocking_policy->disabled_sites.size() : 0;
    return succeed();
}

// What this view's session does with a permission prompt for a site: whether its policy blocks the permission, and
// the site's own decision (0 none, 1 allow, 2 block).
extern "C" int32_t elaris_ladybird_test_view_permission(ElarisLadybirdView* handle, char const* site, char const* key,
                                                        int32_t* blocked, int32_t* decision) {
    if (!handle || !site || !key || !blocked || !decision || !on_owner_thread(handle->bridge))
        return fail("invalid permission probe");
    auto name = permission_name(AK::StringView{key, strlen(key)});
    auto url = URL::Parser::basic_parse(AK::StringView{site, strlen(site)});
    if (!name.has_value() || !url.has_value())
        return fail("invalid permission probe");
    auto& session = handle->view->session();
    *blocked = blocked_by_policy(*handle->bridge, session, *name);
    auto found = session.permission_manager->decision(*name, url->origin());
    *decision = found == WebView::PermissionDecision::Allow ? 1 : found == WebView::PermissionDecision::Block ? 2 : 0;
    return succeed();
}

// The force-dark setting this view's pages were last given, as the page sees it.
extern "C" int32_t elaris_ladybird_test_view_force_dark(ElarisLadybirdView* handle, int32_t* enabled,
                                                        uint64_t* overrides) {
    if (!handle || !enabled || !overrides || !on_owner_thread(handle->bridge))
        return fail("invalid force-dark probe");
    *enabled = handle->view->force_dark_enabled();
    *overrides = handle->view->force_dark_override_count();
    return succeed();
}

extern "C" int32_t elaris_ladybird_test_reset_private_session(ElarisLadybird* bridge) {
    auto deadline = MonotonicTime::now() + AK::Duration::from_seconds(5);
    int32_t result;
    while ((result = elaris_ladybird_reset_private_session(bridge)) == 1) {
        if (MonotonicTime::now() >= deadline || elaris_ladybird_wait(bridge, 4000) < 0)
            return fail("private retirement did not drain");
    }
    return result;
}

extern "C" int32_t elaris_ladybird_test_start_private_download(ElarisLadybirdView* view, char const* url,
                                                               char const* filename) {
    if (!view || !url || !filename || !on_owner_thread(view->bridge) ||
        view->view->is_private() != WebView::IsPrivate::Yes)
        return fail("private download probe requires a private view");
    auto parsed = URL::Parser::basic_parse(AK::StringView(url, std::char_traits<char>::length(url)));
    if (!parsed.has_value())
        return fail("invalid test URL");
    auto destination = s_application->default_path_for_downloaded_file(filename);
    if (destination.is_error())
        return fail("could not create private download destination");
    s_application->file_downloader().download_file(WebView::IsPrivate::Yes, *parsed, destination.release_value(),
                                                   WebView::FileDownloader::MayReplaceDestination::No);
    return succeed();
}

// Only exercise the secondary session's own child. The test supplies neither a PID nor a session ID.
extern "C" uint64_t elaris_ladybird_test_session_child(ElarisLadybirdView* handle, bool network, bool terminate) {
    if (!handle || !on_owner_thread(handle->bridge))
        return 0;
    auto& session = handle->view->session();
    if (!handle->bridge->sessions.contains(session.id()) || session.retired())
        return 0;
    uint64_t child = 0;
    WebView::Application::process_manager().for_each_process([&](WebView::Process& process) {
        if (child || process.pid() <= 1)
            return;
        if (!network && process.type() == WebView::ProcessType::WebContent) {
            auto client = process.client<WebView::WebContentClient>();
            if (client && &client->session() == &session && client->is_open() &&
                &handle->view->page().client() == client.ptr())
                child = process.child_id();
        } else if (network && process.type() == WebView::ProcessType::RequestServer) {
            auto client = process.client<Requests::RequestControlClient>();
            if (!client || !client->is_open())
                return;
            WebView::Application::request_server_manager().for_each_instance([&](auto& instance) {
                if (&instance.session() == &session && instance.site().has_value() &&
                    &instance.control_client() == client.ptr())
                    child = process.child_id();
                return IterationDecision::Continue;
            });
        }
        if (child && terminate && ::kill(process.pid(), SIGKILL) != 0)
            child = 0;
    });
    return child;
}

extern "C" uint64_t elaris_ladybird_test_private_request_servers(ElarisLadybird* bridge) {
    if (!bridge || !s_application || !on_owner_thread(bridge))
        return 0;
    uint64_t count = 0;
    WebView::Application::request_server_manager().for_each_instance([&](auto& instance) {
        if (instance.session().is_private() == WebView::IsPrivate::Yes)
            ++count;
        return IterationDecision::Continue;
    });
    return count;
}
#endif

extern "C" int32_t elaris_ladybird_set_display_refresh_rate(ElarisLadybirdView* view, double refresh_rate) {
    return elaris_ladybird_set_display_metadata(view, 0, refresh_rate);
}

extern "C" int32_t elaris_ladybird_set_display_metadata(ElarisLadybirdView* view, uint32_t display_id,
                                                        double refresh_rate) {
    if (!view || !(refresh_rate > 0.0) || !std::isfinite(refresh_rate))
        return fail("a view and positive finite display refresh rate are required");
    if (!on_owner_thread(view->bridge))
        return fail("display refresh rate must be set on the initialization thread");
    Optional<u64> hardware_display;
    if (display_id != 0)
        hardware_display = display_id;
    // No HDR headroom is advertised for SDR; zero is an invalid HDR value.
    view->view->set_display_metadata(hardware_display, refresh_rate, {});
    return succeed();
}

extern "C" int32_t elaris_ladybird_load(ElarisLadybirdView* handle, char const* url) {
    if (!handle || !url)
        return fail("view and URL are required");
    if (!on_owner_thread(handle->bridge))
        return fail("navigation must run on the initialization thread");
    auto parsed = URL::Parser::basic_parse(AK::StringView(url, std::char_traits<char>::length(url)));
    if (!parsed.has_value())
        return fail("invalid URL");
    handle->view->load_from_browser_ui(parsed.release_value());
    return succeed();
}

extern "C" int32_t elaris_ladybird_discard_prepared(ElarisLadybirdView* handle, uint64_t request) {
    if (!handle || !on_owner_thread(handle->bridge))
        return fail("invalid input view");
    handle->pending_tabs.erase(request);
    return succeed();
}

extern "C" int32_t elaris_ladybird_load_prepared(ElarisLadybirdView* target, uint64_t source, uint64_t request) {
    if (!target || !on_owner_thread(target->bridge))
        return fail("invalid input view");
    for (auto* handle : target->bridge->views) {
        if (handle->id != source)
            continue;
        if (handle->view->session().id() != target->view->session().id())
            return fail("prepared navigation cannot cross browsing sessions");
        auto item = handle->pending_tabs.extract(request);
        if (!item.empty()) {
            target->view->load(AK::move(item.mapped()));
            return succeed();
        }
        break;
    }
    return fail("the prepared link is no longer available");
}

extern "C" int32_t elaris_ladybird_open_context_target(ElarisLadybirdView* handle, uint64_t request, int32_t new_tab) {
    if (!handle || !on_owner_thread(handle->bridge))
        return fail("invalid input view");
    if (handle->menu_request == request && handle->menu_target.has_value()) {
        auto navigation = handle->menu_target.release_value();
        if (new_tab)
            handle->view->open_navigation_in_new_tab(AK::move(navigation), Web::HTML::ActivateTab::No);
        else
            handle->view->load(AK::move(navigation));
    }
    return succeed();
}

extern "C" int32_t elaris_ladybird_prepare_context_target(ElarisLadybirdView* handle, uint64_t request) {
    if (!handle || !on_owner_thread(handle->bridge))
        return fail("invalid input view");
    if (handle->menu_request != request || !handle->menu_target.has_value())
        return fail("the context menu's link is no longer available");
    handle->pending_tabs.insert_or_assign(request, handle->menu_target.release_value());
    return succeed();
}

extern "C" int32_t elaris_ladybird_peek_context_target(ElarisLadybirdView* handle, uint64_t request) {
    if (!handle || !on_owner_thread(handle->bridge))
        return fail("invalid input view");
    if (handle->menu_request == request && handle->menu_target.has_value())
        handle->view->open_navigation_in_new_tab(handle->menu_target.release_value(), Elaris::peek_disposition);
    return succeed();
}

extern "C" int32_t elaris_ladybird_copy_context_image(ElarisLadybirdView* handle, uint64_t request) {
    if (!handle || !on_owner_thread(handle->bridge))
        return fail("invalid input view");
    if (handle->menu_request != request || !handle->menu_image_copyable)
        return fail("the context menu's image is no longer available");
    handle->view->copy_context_menu_image();
    return succeed();
}

extern "C" int32_t elaris_ladybird_click_extension_menu_item(ElarisLadybirdView* handle, uint64_t item_id,
                                                             uint32_t modifiers) {
    if (!handle || !on_owner_thread(handle->bridge))
        return fail("invalid input view");
    WebView::ExtensionMenus::click(*handle->view, item_id, modifiers);
    return succeed();
}

extern "C" int32_t elaris_ladybird_playback(ElarisLadybirdView* handle, int32_t action, double seconds) {
    if (!handle || !on_owner_thread(handle->bridge))
        return fail("invalid input view");
    using Action = Web::Bindings::MediaSessionAction;
    Action command;
    Optional<double> seek;
    switch (action) {
    case ELARIS_PLAYBACK_PLAY:
        command = Action::Play;
        break;
    case ELARIS_PLAYBACK_PAUSE:
        command = Action::Pause;
        break;
    case ELARIS_PLAYBACK_PREVIOUS:
        command = Action::Previoustrack;
        break;
    case ELARIS_PLAYBACK_NEXT:
        command = Action::Nexttrack;
        break;
    case ELARIS_PLAYBACK_SEEK:
        if (!std::isfinite(seconds) || seconds < 0)
            return fail("invalid playback position");
        command = Action::Seekto;
        seek = seconds;
        break;
    default:
        return fail("unknown playback action");
    }
    s_application->media_session_coordinator().handle_action_for_view(handle->view->view_id(), command, {}, seek);
    return succeed();
}

extern "C" int32_t elaris_ladybird_media_action(ElarisLadybirdView* handle, int32_t action) {
    if (!handle || !on_owner_thread(handle->bridge))
        return fail("invalid input view");
    switch (action) {
    case ELARIS_LADYBIRD_MEDIA_TOGGLE_PLAY:
        handle->view->do_context_menu_media_action(WebView::ContextMenuMediaAction::TogglePlay);
        break;
    case ELARIS_LADYBIRD_MEDIA_TOGGLE_MUTE:
        handle->view->do_context_menu_media_action(WebView::ContextMenuMediaAction::ToggleMute);
        break;
    case ELARIS_LADYBIRD_MEDIA_TOGGLE_PICTURE_IN_PICTURE:
        handle->view->do_context_menu_media_action(WebView::ContextMenuMediaAction::TogglePictureInPicture);
        break;
    default:
        return fail("unknown media action");
    }
    return succeed();
}

extern "C" int32_t elaris_ladybird_set_muted(ElarisLadybirdView* handle, int32_t muted) {
    if (!handle || !on_owner_thread(handle->bridge))
        return fail("invalid input view");
    handle->view->set_page_mute_state(muted ? Web::HTML::MuteState::Muted : Web::HTML::MuteState::Unmuted);
    return succeed();
}

extern "C" int32_t elaris_ladybird_find(ElarisLadybirdView* handle, char const* query, uint64_t request_id) {
    if (!handle || !query)
        return fail("view and find query are required");
    if (!on_owner_thread(handle->bridge))
        return fail("find requests must run on the initialization thread");
    handle->pending_find_requests.push_back(request_id);
    auto utf8_query = AK::StringView(query, std::char_traits<char>::length(query));
    handle->view->find_in_page(Utf16String::from_utf8(utf8_query), CaseSensitivity::CaseInsensitive);
    return succeed();
}

extern "C" int32_t elaris_ladybird_find_next(ElarisLadybirdView* handle, uint64_t request_id) {
    if (!handle)
        return fail("view is required");
    if (!on_owner_thread(handle->bridge))
        return fail("find navigation must run on the initialization thread");
    handle->pending_find_requests.push_back(request_id);
    handle->view->find_in_page_next_match();
    return succeed();
}

extern "C" int32_t elaris_ladybird_find_previous(ElarisLadybirdView* handle, uint64_t request_id) {
    if (!handle)
        return fail("view is required");
    if (!on_owner_thread(handle->bridge))
        return fail("find navigation must run on the initialization thread");
    handle->pending_find_requests.push_back(request_id);
    handle->view->find_in_page_previous_match();
    return succeed();
}

extern "C" int32_t elaris_ladybird_reply_to_dialog(ElarisLadybirdView* handle, uint64_t request_id, int32_t accepted,
                                                   uint8_t const* response, size_t response_size) {
    if (!handle || !on_owner_thread(handle->bridge) || (response_size && !response))
        return fail("invalid page dialog response");
    if (!request_id || handle->dialog.id != request_id)
        return succeed();
    auto bytes = response_size ? AK::StringView{response, response_size} : AK::StringView{};
    if (!Utf8View(bytes).validate())
        return fail("invalid UTF-8 page dialog response");
    auto text = Utf16String::from_utf8(bytes);
    finish_page_dialog(*handle, accepted != 0, AK::move(text));
    return succeed();
}

extern "C" int32_t elaris_ladybird_reply_to_picker(ElarisLadybirdView* handle, uint64_t request_id,
                                                   uint8_t const* response, size_t response_size) {
    if (!handle || !on_owner_thread(handle->bridge) || (!response && response_size))
        return fail("invalid form picker response");
    if (!request_id || handle->picker_id != request_id)
        return succeed();
    if (!response || handle->picker_document != handle->view->traversable().active_document().id()) {
        cancel_form_picker(*handle, true);
        return succeed();
    }
    auto value = AK::StringView{response, response_size};
    switch (handle->picker) {
    case FormPicker::None:
        return succeed();
    case FormPicker::File: {
        Vector<Web::HTML::SelectedFile> files;
        auto paths = value.split_view('\0');
        if (paths.size() > 1 && !handle->picker_allows_multiple)
            return fail("file picker accepts only one file");
        for (auto path : paths) {
            auto filename = AK::LexicalPath::basename(path);
            if (!Utf8View(filename).validate())
                continue;
            auto file = WebView::create_selected_file(AK::ByteString{path});
            if (!file.is_error())
                files.append(file.release_value());
        }
        handle->view->file_picker_closed(AK::move(files));
        break;
    }
    case FormPicker::Color:
        handle->view->color_picker_update(Gfx::Color::from_string(value), Web::HTML::ColorPickerUpdateState::Closed);
        break;
    case FormPicker::Date:
        if (!Utf8View(value).validate())
            return fail("invalid date picker text");
        handle->view->date_picker_closed(Utf16String::from_utf8(value));
        break;
    case FormPicker::Select: {
        auto option = value.to_number<uint32_t>();
        if (option.has_value() && std::find(handle->picker_options.begin(), handle->picker_options.end(), *option) ==
                                      handle->picker_options.end())
            return fail("invalid select option");
        handle->view->select_dropdown_closed(handle->select_request_id, option);
        break;
    }
    }
    cancel_form_picker(*handle, false);
    return succeed();
}

extern "C" int32_t elaris_ladybird_preflight_close(ElarisLadybirdView* handle) {
    if (!handle || !on_owner_thread(handle->bridge))
        return fail("close preflight requires the view owner thread");
    auto report = [handle](bool approved) { emit(handle, ELARIS_LADYBIRD_CLOSE_DECISION, {}, approved); };
    if (handle->view->needs_beforeunload_check()) {
        finish_page_dialog(*handle, false);
        handle->view->request_close_preflight(AK::move(report));
    } else {
        report(true);
    }
    return succeed();
}

extern "C" int32_t elaris_ladybird_find_end(ElarisLadybirdView* handle) {
    if (!handle)
        return fail("view is required");
    if (!on_owner_thread(handle->bridge))
        return fail("find dismissal must run on the initialization thread");
    handle->view->find_in_page_end();
    return succeed();
}

extern "C" int32_t elaris_ladybird_discard(ElarisLadybirdView* handle, int32_t memory_pressure, int32_t force) {
    if (!handle)
        return fail("view is required");
    if (!on_owner_thread(handle->bridge))
        return fail("tabs must be put to sleep on the initialization thread");
    auto reason = memory_pressure ? WebView::ViewImplementation::DiscardReason::MemoryPressure
                                  : WebView::ViewImplementation::DiscardReason::Inactivity;
    handle->discard_for_memory_pressure = memory_pressure != 0;
    handle->discard_forced = force != 0;
    auto blockers = handle->view->discard_blockers(reason, MonotonicTime::now());
    if (force ? has_flag(blockers, WebView::DiscardBlockers::Visible) : blockers != WebView::DiscardBlockers::None) {
        emit_discard(*handle, false);
        return succeed();
    }
    // The tab's pages save the state of their history entries first, then on_discard_requested runs.
    handle->discard_requested_by_host = true;
    handle->view->request_discard(reason);
    return succeed();
}

extern "C" int32_t elaris_ladybird_restore_discarded(ElarisLadybirdView* handle) {
    if (!handle)
        return fail("view is required");
    if (!on_owner_thread(handle->bridge))
        return fail("tabs must wake on the initialization thread");
    auto discarded = s_discarded_tabs.find(handle->id);
    if (discarded == s_discarded_tabs.end())
        return 0;
    if (discarded->second.session.ptr() != &handle->view->session() || handle->view->session().retired())
        return fail("discarded tab cannot cross browsing sessions");
    auto tab = AK::move(discarded->second);
    s_discarded_tabs.erase(discarded);
    handle->view->restore_state_of_discarded_tab(tab.state_id);
    if (handle->view->restore_session_history_from_snapshot(AK::move(tab.history)).is_error())
        return 0;
    if (tab.pending_load.has_value())
        handle->view->load_from_browser_ui(tab.pending_load.release_value());
    return 1;
}

extern "C" void elaris_ladybird_forget_discarded(uint64_t view_id) {
    auto discarded = s_discarded_tabs.find(view_id);
    if (discarded == s_discarded_tabs.end())
        return;
    WebView::ViewImplementation::forget_state_of_discarded_tab(discarded->second.state_id);
    s_discarded_tabs.erase(discarded);
}

extern "C" int32_t elaris_ladybird_take_screenshot(ElarisLadybirdView* handle, int32_t full) {
    if (!handle)
        return fail("view is required");
    if (!on_owner_thread(handle->bridge))
        return fail("screenshots must be taken on the initialization thread");
    auto type =
        full ? WebView::ViewImplementation::ScreenshotType::Full : WebView::ViewImplementation::ScreenshotType::Visible;
    s_application->saving_screenshot = true;
    auto weak_view = handle->view->make_weak_ptr();
    handle->view->take_screenshot(type)
        ->when_resolved([weak_view, handle](LexicalPath const& path) {
            s_application->saving_screenshot = false;
            if (weak_view)
                emit(handle, ELARIS_LADYBIRD_SCREENSHOT, path.string().characters(), 1);
        })
        .when_rejected([weak_view, handle](Error const& error) {
            s_application->saving_screenshot = false;
            if (weak_view)
                emit(handle, ELARIS_LADYBIRD_SCREENSHOT, ByteString::formatted("{}", error).characters(), 0);
        });
    return succeed();
}

extern "C" int32_t elaris_ladybird_selected_text(ElarisLadybirdView* handle, uint64_t request_id) {
    if (!handle)
        return fail("view is required");
    if (!on_owner_thread(handle->bridge))
        return fail("selected text must be read on the initialization thread");
    auto weak_view = handle->view->make_weak_ptr();
    handle->view->selected_text()->when_resolved(
        [weak_view = AK::move(weak_view), handle, request_id](ByteString const& selection) {
            if (!weak_view || !handle->bridge->callback)
                return;
            ElarisLadybirdEvent event{};
            event.kind = ELARIS_LADYBIRD_SELECTED_TEXT;
            event.view_id = handle->id;
            event.text = selection.is_empty() ? "" : selection.characters();
            event.request_id = request_id;
            handle->bridge->callback(handle->bridge->context, &event);
        });
    return succeed();
}

extern "C" int32_t elaris_ladybird_paste(ElarisLadybirdView* handle, ElarisLadybirdClipboard const* clipboard,
                                         int32_t plain_text_only) {
    if (!handle || !clipboard || (!clipboard->text && clipboard->text_length) ||
        (!clipboard->html && clipboard->html_length) || (!clipboard->png && clipboard->png_length))
        return fail("view and clipboard are required");
    if (!on_owner_thread(handle->bridge))
        return fail("edits must be sent on the initialization thread");

    // The engine reads the clipboard the application holds, so the paste puts its representations there first.
    Vector<Web::Clipboard::SystemClipboardRepresentation> representations;
    auto add = [&](String name, uint8_t const* bytes, size_t length) {
        if (length)
            representations.append(
                {.name = AK::move(name), .data = ByteString(reinterpret_cast<char const*>(bytes), length)});
    };
    add("text/plain"_string, clipboard->text, clipboard->text_length);
    add("text/html"_string, clipboard->html, clipboard->html_length);
    add("image/png"_string, clipboard->png, clipboard->png_length);
    if (representations.is_empty())
        return succeed();

    s_application->insert_clipboard_item(
        Web::Clipboard::SystemClipboardItem{.system_clipboard_representations = AK::move(representations)});
    handle->view->paste_from_clipboard(plain_text_only ? Web::Clipboard::PasteMode::PlainTextOnly
                                                       : Web::Clipboard::PasteMode::AllMimeTypes);
    return succeed();
}

extern "C" int32_t elaris_ladybird_answer_pointer_lock(ElarisLadybirdView* handle, int32_t granted) {
    if (!handle)
        return fail("view is required");
    if (!on_owner_thread(handle->bridge))
        return fail("pointer lock must be answered on the initialization thread");
    if (granted)
        handle->view->did_capture_pointer();
    else
        handle->view->exit_pointer_lock();
    return succeed();
}

extern "C" int32_t elaris_ladybird_release_pointer_lock(ElarisLadybirdView* handle) {
    if (!handle)
        return fail("view is required");
    if (!on_owner_thread(handle->bridge))
        return fail("pointer lock must be released on the initialization thread");
    handle->view->exit_pointer_lock();
    return succeed();
}

extern "C" int32_t elaris_ladybird_edit(ElarisLadybirdView* handle, ElarisEdit command, uint8_t const* bytes,
                                        size_t length) {
    if (!handle || !on_owner_thread(handle->bridge) || (!bytes && length))
        return fail("invalid edit");
    auto text = AK::StringView(reinterpret_cast<char const*>(bytes), length);
    auto& view = *handle->view;
    switch (command) {
    case ELARIS_EDIT_COPY:
        view.copy_selection();
        break;
    case ELARIS_EDIT_CUT:
        view.cut_selection();
        break;
    case ELARIS_EDIT_SELECT_ALL:
        view.select_all();
        break;
    case ELARIS_EDIT_MARK:
        view.set_marked_text_from_input_method(Utf16String::from_utf8(text));
        break;
    case ELARIS_EDIT_COMMIT:
        view.commit_text_from_input_method(Utf16String::from_utf8(text));
        break;
    default:
        return fail("unknown edit");
    }
    return succeed();
}

extern "C" int32_t elaris_ladybird_navigation_items(ElarisLadybirdView* handle, int32_t direction, uint64_t request) {
    if (!handle || !on_owner_thread(handle->bridge))
        return fail("session history requires a live view on the initialization thread");
    if (direction != -1 && direction != 1)
        return fail("invalid session history direction");

    AK::JsonArray items;
    for (auto const& target : handle->view->session_history_traversal_items(direction)) {
        AK::JsonObject item;
        item.set("step"sv, target.step);
        item.set("url"sv, target.url.to_string());
        items.must_append(AK::move(item));
    }
    auto json = items.serialized().to_byte_string();
    ElarisLadybirdEvent event{};
    event.kind = ELARIS_LADYBIRD_NAVIGATION_ITEMS;
    event.view_id = handle->id;
    event.request_id = request;
    event.text = json.characters();
    if (handle->bridge->callback)
        handle->bridge->callback(handle->bridge->context, &event);
    return succeed();
}

extern "C" int32_t elaris_ladybird_traverse_to_step(ElarisLadybirdView* handle, int32_t step) {
    if (!handle || !on_owner_thread(handle->bridge))
        return fail("session history requires a live view on the initialization thread");
    handle->view->traverse_the_history_to_step(step);
    return succeed();
}

extern "C" int32_t elaris_ladybird_reload(ElarisLadybirdView* handle) {
    if (!handle)
        return fail("view is required");
    if (!on_owner_thread(handle->bridge))
        return fail("navigation must run on the initialization thread");
    handle->view->reload();
    return succeed();
}

extern "C" int32_t elaris_ladybird_view_source(ElarisLadybirdView* handle) {
    if (!handle)
        return fail("view is required");
    if (!on_owner_thread(handle->bridge))
        return fail("view source must run on the initialization thread");
    if (!handle->view->can_view_source())
        return succeed();
    handle->source_requested = true;
    handle->view->get_source();
    return succeed();
}

extern "C" int32_t elaris_ladybird_reload_bypassing_cache(ElarisLadybirdView* handle) {
    if (!handle)
        return fail("view is required");
    if (!on_owner_thread(handle->bridge))
        return fail("navigation must run on the initialization thread");
    handle->view->reload(WebView::BypassCache::Yes);
    return succeed();
}

extern "C" int32_t elaris_ladybird_set_zoom(ElarisLadybirdView* handle, double zoom) {
    if (!handle)
        return fail("view is required");
    if (!on_owner_thread(handle->bridge))
        return fail("zoom must run on the initialization thread");
    if (!std::isfinite(zoom) || zoom <= 0)
        return fail("zoom must be finite and positive");
    handle->view->set_zoom(zoom);
    handle->page_zoom = handle->view->zoom_level();
    return succeed();
}

extern "C" int32_t elaris_ladybird_stop_loading(ElarisLadybirdView* handle) {
    if (!handle)
        return fail("view is required");
    if (!on_owner_thread(handle->bridge))
        return fail("navigation must run on the initialization thread");
    handle->view->stop_loading();
    return succeed();
}

extern "C" int32_t elaris_ladybird_traverse_history(ElarisLadybirdView* handle, int32_t delta) {
    if (!handle)
        return fail("view is required");
    if (!on_owner_thread(handle->bridge))
        return fail("navigation must run on the initialization thread");
    handle->view->traverse_the_history_by_delta(delta);
    return succeed();
}

extern "C" int32_t elaris_ladybird_set_visible(ElarisLadybirdView* handle, int32_t visible) {
    if (!handle)
        return fail("view is required");
    if (!on_owner_thread(handle->bridge))
        return fail("visibility must change on the initialization thread");
    handle->view->set_system_visibility_state(visible ? Web::HTML::VisibilityState::Visible
                                                      : Web::HTML::VisibilityState::Hidden);
    // HeadlessWebView assumes it is the only tab in its window. A background Elaris tab must not stay current.
    handle->view->set_current_tab_of_window(visible != 0);
    if (visible && extension_eligible(handle)) {
        handle->bridge->last_active_extension_view = handle;
        if (handle->extensions_dirty)
            s_application->send_extensions(*handle);
        s_application->show_next_extension_prompt();
    }
    // Shown while its pages saved their history for a sleep, the tab stays awake. Ladybird drops the request without
    // a word then, so answer it here.
    if (visible && std::exchange(handle->discard_requested_by_host, false))
        emit_discard(*handle, false);
    return succeed();
}

extern "C" int32_t elaris_ladybird_resize(ElarisLadybirdView* handle, int32_t width, int32_t height,
                                          double device_pixel_ratio) {
    if (!handle || width <= 0 || height <= 0 || !(device_pixel_ratio > 0))
        return fail("view, positive dimensions and a positive device pixel ratio are required");
    if (!on_owner_thread(handle->bridge))
        return fail("resize must run on the initialization thread");
#if defined(AK_OS_MACOS)
    handle->view->resize_hosted_view(handle->id, width, height, device_pixel_ratio);
#else
    handle->view->set_viewport({width, height}, device_pixel_ratio);
#endif
#if defined(AK_OS_LINUX)
    apply_web_fullscreen(*handle);
#endif
    return succeed();
}

// The displayed frame's CPU bitmap. Backing stores are reused, so the bitmap can be larger than the frame.
static RefPtr<Gfx::Bitmap> displayed_bitmap(ElarisLadybirdView const& handle, Gfx::IntSize& size,
                                            double& device_pixel_ratio) {
    auto frame = handle.view->backing_stores().displayed_frame();
    if (!frame.has_value() || !frame->shared_image_buffer || frame->size.is_empty())
        return nullptr;
    auto bitmap = frame->shared_image_buffer->bitmap_if_present();
    if (!bitmap)
        return nullptr;
    size = {std::min(frame->size.width(), bitmap->width()), std::min(frame->size.height(), bitmap->height())};
    device_pixel_ratio = frame->device_pixel_ratio;
    return bitmap;
}

extern "C" int32_t elaris_ladybird_frame(ElarisLadybirdView* handle, ElarisLadybirdFrame* out_frame) {
    if (!handle || !out_frame)
        return fail("view and output frame are required");
    if (!on_owner_thread(handle->bridge))
        return fail("frames must be read on the initialization thread");
    Gfx::IntSize size;
    double device_pixel_ratio = 1;
    if (!displayed_bitmap(*handle, size, device_pixel_ratio)) {
#if defined(AK_OS_MACOS) || defined(AK_OS_LINUX)
        // A frame shared with the host's GPU may have no CPU bitmap at all.
        auto displayed = handle->view->backing_stores().displayed_frame();
        if (handle->view->gpu_frames() && displayed.has_value() && !displayed->size.is_empty()) {
            *out_frame = {displayed->size.width(),
                          displayed->size.height(),
                          displayed->size.width() * 4,
                          ELARIS_LADYBIRD_PIXEL_FORMAT_RGBA8,
                          displayed->device_pixel_ratio,
                          0,
                          0,
                          displayed->size.width(),
                          displayed->size.height(),
                          handle->view->serial()};
            return succeed();
        }
#endif
        s_last_error.clear();
        return ELARIS_LADYBIRD_NO_FRAME;
    }
    auto damage = size == handle->copied_size ? handle->view->damage().intersected({{}, size}) : Gfx::IntRect{{}, size};
    *out_frame = {size.width(),       size.height(),
                  size.width() * 4,   ELARIS_LADYBIRD_PIXEL_FORMAT_RGBA8,
                  device_pixel_ratio, damage.x(),
                  damage.y(),         damage.width(),
                  damage.height(),    handle->view->serial()};
    return succeed();
}

// Copies one row of native-order pixels as opaque RGBA bytes. The format is fixed per call and the
// buffers cannot overlap, so the compiler vectorizes the loop. Inlined, GCC at -O2 loses the
// no-overlap hint and copies one pixel at a time, about twice as slow.
template <bool swap_red_blue>
[[gnu::noinline]] static void copy_row_as_rgba(u32 const* __restrict source, uint8_t* __restrict destination,
                                               int width) {
    for (int x = 0; x < width; ++x) {
        auto pixel = source[x];
        if constexpr (swap_red_blue)
            pixel = (pixel & 0x0000ff00U) | ((pixel >> 16) & 0xffU) | ((pixel & 0xffU) << 16);
        pixel |= 0xff000000U;
        std::memcpy(destination + static_cast<size_t>(x) * 4, &pixel, sizeof(pixel));
    }
}

extern "C" int32_t elaris_ladybird_copy_frame(ElarisLadybirdView* handle, uint8_t* rgba, size_t length) {
    if (!handle || !rgba)
        return fail("view and pixel buffer are required");
    if (!on_owner_thread(handle->bridge))
        return fail("frames must be read on the initialization thread");
    Gfx::IntSize size;
    double device_pixel_ratio = 1;
    auto bitmap = displayed_bitmap(*handle, size, device_pixel_ratio);
    if (!bitmap)
        return fail("the view has no frame to copy");
    auto row_length = static_cast<size_t>(size.width()) * 4;
    if (length != row_length * static_cast<size_t>(size.height()))
        return fail("pixel buffer does not match the displayed frame");

    // Whole pixels at a time: the source is BGRx or RGBx in native order; the host wants RGBA bytes.
    auto red_is_low_byte =
        bitmap->format() == Gfx::BitmapFormat::RGBA8888 || bitmap->format() == Gfx::BitmapFormat::RGBx8888;
    for (int y = 0; y < size.height(); ++y) {
        auto* destination = rgba + static_cast<size_t>(y) * row_length;
        if (red_is_low_byte)
            copy_row_as_rgba<false>(bitmap->scanline(y), destination, size.width());
        else
            copy_row_as_rgba<true>(bitmap->scanline(y), destination, size.width());
    }
    handle->copied_size = size;
    handle->view->clear_damage();
    return succeed();
}

extern "C" int32_t elaris_ladybird_gpu_frames_supported() {
#if defined(AK_OS_MACOS)
    return 1;
#elif defined(AK_OS_LINUX) && defined(USE_VULKAN_DMABUF_IMAGES)
    // Without a working Vulkan the Compositor paints on the CPU, so the host shows bitmaps instead.
    return Elaris::vulkan_usable(s_presentation_gpu) ? 1 : 0;
#else
    return 0;
#endif
}

extern "C" int32_t elaris_ladybird_set_gpu_frames(ElarisLadybirdView* handle, int32_t enabled) {
    if (!handle)
        return fail("view is required");
    if (!on_owner_thread(handle->bridge))
        return fail("frame presentation must change on the initialization thread");
#if defined(AK_OS_MACOS) || (defined(AK_OS_LINUX) && defined(USE_VULKAN_DMABUF_IMAGES))
    if (!handle->view->set_gpu_frames(enabled != 0))
        return fail("no GPU is available to share frames with");
    return succeed();
#else
    (void)enabled;
    return fail("GPU frames are not available on this platform");
#endif
}

extern "C" int32_t elaris_ladybird_set_remote_layer(ElarisLadybirdView* handle, int32_t enabled) {
    if (!handle)
        return fail("view is required");
    if (!on_owner_thread(handle->bridge))
        return fail("frame presentation must change on the initialization thread");
#if defined(AK_OS_MACOS)
    handle->view->set_hosts_remote_layer(enabled != 0);
    return succeed();
#else
    (void)enabled;
    return fail("remote layers are only available on macOS");
#endif
}

extern "C" int32_t elaris_ladybird_request_snapshot(ElarisLadybirdView* handle, uint64_t revision) {
    if (!handle)
        return fail("view is required");
    if (!on_owner_thread(handle->bridge))
        return fail("snapshots must be requested on the initialization thread");
    // A reply belongs to this view instance and navigation, even if its host id is reused.
    auto* bridge = handle->bridge;
    auto id = handle->id;
    auto generation = std::weak_ptr(handle->snapshot_generation);
    auto navigation = *handle->snapshot_generation;
    handle->view->take_frame_snapshot([bridge, id, generation, navigation,
                                       revision](Optional<Gfx::ShareableBitmap> snapshot) {
        auto current = generation.lock();
        if (!current || *current != navigation)
            return;
        auto it =
            std::find_if(bridge->views.begin(), bridge->views.end(), [id](auto const* view) { return view->id == id; });
        if (it == bridge->views.end() || (*it)->snapshot_generation != current)
            return;
        auto const* bitmap = snapshot.has_value() && snapshot->is_valid() ? snapshot->bitmap() : nullptr;
        emit_bitmap(*it, ELARIS_LADYBIRD_SNAPSHOT, bitmap, revision);
    });
    return succeed();
}

extern "C" int32_t elaris_ladybird_gpu_frame(ElarisLadybirdView* handle, ElarisLadybirdGpuFrame* out_frame) {
    if (!handle || !out_frame)
        return fail("view and output frame are required");
    if (!on_owner_thread(handle->bridge))
        return fail("frames must be read on the initialization thread");
#if defined(AK_OS_MACOS)
    auto* blitter = handle->view->blitter();
    if (!blitter)
        return fail("the view does not present GPU frames");
    auto frame = handle->view->backing_stores().displayed_frame();
    if (!frame.has_value() || !frame->shared_image_buffer || frame->size.is_empty()) {
        s_last_error.clear();
        return ELARIS_LADYBIRD_NO_FRAME;
    }
    auto const& source = frame->shared_image_buffer->iosurface_handle();
    // The backing store can be larger than the frame, which is its top-left corner.
    auto width = std::min(frame->size.width(), static_cast<int>(source.width()));
    auto height = std::min(frame->size.height(), static_cast<int>(source.height()));
    void* copy = nullptr;
    switch (blitter->copy(source.core_foundation_pointer(), width, height, handle->view->serial(), &copy)) {
    case Elaris::FrameBlitter::Result::Copied:
        handle->view->did_copy_frame();
        break;
    case Elaris::FrameBlitter::Result::Busy:
        s_last_error.clear();
        return ELARIS_LADYBIRD_BUSY;
    case Elaris::FrameBlitter::Result::Failed:
        return fail("could not copy the frame on the GPU");
    }
    *out_frame = {};
    out_frame->io_surface = copy;
    out_frame->width = width;
    out_frame->height = height;
    out_frame->device_pixel_ratio = frame->device_pixel_ratio;
    out_frame->serial = handle->view->serial();
    return succeed();
#elif defined(AK_OS_LINUX) && defined(USE_VULKAN_DMABUF_IMAGES)
    if (!handle->view->gpu_frames())
        return fail("the view does not present GPU frames");
    auto frame = handle->view->backing_stores().displayed_frame();
    if (!frame.has_value() || !frame->shared_image_buffer || frame->size.is_empty()) {
        s_last_error.clear();
        return ELARIS_LADYBIRD_NO_FRAME;
    }
    auto const* dmabuf = frame->shared_image_buffer->linux_dmabuf_handle();
    if (!dmabuf && frame->shared_image_buffer->bitmap_if_present()) {
        s_last_error.clear();
        return ELARIS_LADYBIRD_BITMAP_FRAME;
    }
    if (!dmabuf || dmabuf->planes.size() != 1)
        return fail("the frame is not a single-plane dmabuf");
    if (!frame->bitmap_id.has_value()) {
        s_last_error.clear();
        return ELARIS_LADYBIRD_NO_FRAME;
    }
    auto const& plane = dmabuf->planes[0];
    if (plane.object_index >= dmabuf->objects.size())
        return fail("the frame's dmabuf plane has no object");
    // The host owns the descriptor it is given, so it keeps the buffer past this view's own use of it.
    auto fd = dup(dmabuf->objects[plane.object_index].fd());
    if (fd < 0)
        return fail("could not duplicate the frame's dmabuf descriptor");
    *out_frame = {};
    out_frame->dmabuf_fd = fd;
    out_frame->dmabuf_offset = plane.offset;
    out_frame->dmabuf_stride = plane.pitch;
    out_frame->dmabuf_modifier = dmabuf->modifier;
    out_frame->dmabuf_format = dmabuf->drm_format;
    out_frame->dmabuf_width = dmabuf->size.width();
    out_frame->dmabuf_height = dmabuf->size.height();
    out_frame->bitmap_id = *frame->bitmap_id;
    // The backing store can be larger than the frame, which is its top-left corner.
    out_frame->width = std::min(frame->size.width(), dmabuf->size.width());
    out_frame->height = std::min(frame->size.height(), dmabuf->size.height());
    out_frame->device_pixel_ratio = frame->device_pixel_ratio;
    out_frame->serial = handle->view->serial();
    handle->view->did_take_frame(*frame->bitmap_id);
    return succeed();
#else
    return fail("GPU frames are not available on this platform");
#endif
}

extern "C" int32_t elaris_ladybird_release_frames(ElarisLadybirdView* handle, uint64_t completed_serial) {
    if (!handle)
        return fail("view is required");
    if (!on_owner_thread(handle->bridge))
        return fail("frames must be released on the initialization thread");
#if defined(AK_OS_MACOS)
    if (auto* blitter = handle->view->blitter())
        blitter->release_completed(completed_serial);
#elif defined(AK_OS_LINUX)
    handle->view->release_read(completed_serial);
#else
    (void)completed_serial;
#endif
    return succeed();
}

static Web::UIEvents::KeyModifier to_modifiers(int32_t modifiers) {
    auto result = Web::UIEvents::KeyModifier::Mod_None;
    if (modifiers & ELARIS_LADYBIRD_MOD_ALT)
        result |= Web::UIEvents::KeyModifier::Mod_Alt;
    if (modifiers & ELARIS_LADYBIRD_MOD_CTRL)
        result |= Web::UIEvents::KeyModifier::Mod_Ctrl;
    if (modifiers & ELARIS_LADYBIRD_MOD_SHIFT)
        result |= Web::UIEvents::KeyModifier::Mod_Shift;
    if (modifiers & ELARIS_LADYBIRD_MOD_SUPER)
        result |= Web::UIEvents::KeyModifier::Mod_Super;
    return result;
}

static Web::UIEvents::MouseButton to_buttons(int32_t buttons) {
    auto result = Web::UIEvents::MouseButton::None;
    if (buttons & ELARIS_LADYBIRD_BUTTON_PRIMARY)
        result |= Web::UIEvents::MouseButton::Primary;
    if (buttons & ELARIS_LADYBIRD_BUTTON_SECONDARY)
        result |= Web::UIEvents::MouseButton::Secondary;
    if (buttons & ELARIS_LADYBIRD_BUTTON_MIDDLE)
        result |= Web::UIEvents::MouseButton::Middle;
    if (buttons & ELARIS_LADYBIRD_BUTTON_BACKWARD)
        result |= Web::UIEvents::MouseButton::Backward;
    if (buttons & ELARIS_LADYBIRD_BUTTON_FORWARD)
        result |= Web::UIEvents::MouseButton::Forward;
    return result;
}

extern "C" int32_t elaris_ladybird_mouse_event(ElarisLadybirdView* handle, ElarisLadybirdMouseEvent const* event) {
    if (!handle || !event)
        return fail("view and mouse event are required");
    if (!on_owner_thread(handle->bridge))
        return fail("input must be sent on the initialization thread");

    Web::MouseEvent::Type type;
    switch (event->type) {
    case ELARIS_LADYBIRD_MOUSE_DOWN:
        type = Web::MouseEvent::Type::MouseDown;
        break;
    case ELARIS_LADYBIRD_MOUSE_UP:
        type = Web::MouseEvent::Type::MouseUp;
        break;
    case ELARIS_LADYBIRD_MOUSE_MOVE:
        type = Web::MouseEvent::Type::MouseMove;
        break;
    case ELARIS_LADYBIRD_MOUSE_CANCEL:
        type = Web::MouseEvent::Type::MouseCancel;
        break;
    case ELARIS_LADYBIRD_MOUSE_LEAVE:
        type = Web::MouseEvent::Type::MouseLeave;
        break;
    case ELARIS_LADYBIRD_MOUSE_WHEEL:
        type = Web::MouseEvent::Type::MouseWheel;
        break;
    default:
        return fail("unknown mouse event type");
    }

    Web::ScrollGesturePhase phase;
    switch (event->type == ELARIS_LADYBIRD_MOUSE_WHEEL ? event->wheel_phase : ELARIS_LADYBIRD_WHEEL_PHASE_NONE) {
    case ELARIS_LADYBIRD_WHEEL_PHASE_NONE:
        phase = Web::ScrollGesturePhase::None;
        break;
    case ELARIS_LADYBIRD_WHEEL_PHASE_ONGOING:
        phase = Web::ScrollGesturePhase::Ongoing;
        break;
    case ELARIS_LADYBIRD_WHEEL_PHASE_MOMENTUM:
        phase = Web::ScrollGesturePhase::Momentum;
        break;
    case ELARIS_LADYBIRD_WHEEL_PHASE_ENDED:
        phase = Web::ScrollGesturePhase::Ended;
        break;
    default:
        return fail("unknown wheel phase");
    }

    auto precision = event->wheel_precise ? Web::WheelDeltaPrecision::Precise : Web::WheelDeltaPrecision::Discrete;
    Web::DevicePixelPoint position{event->x, event->y};
    auto mouse = Web::MouseEvent{
        type,
        position,
        position,
        to_buttons(event->button),
        to_buttons(event->buttons),
        to_modifiers(event->modifiers),
        event->wheel_delta_x,
        event->wheel_delta_y,
        Web::wheel_tick_120ths_from_pixel_delta(event->wheel_delta_x, precision),
        Web::wheel_tick_120ths_from_pixel_delta(event->wheel_delta_y, precision),
        precision,
        phase,
        event->click_count,
        nullptr,
    };
    if (event->locked)
        mouse.locked_pointer_movement =
            Gfx::FloatPoint{static_cast<float>(event->locked_movement_x), static_cast<float>(event->locked_movement_y)};
    handle->view->enqueue_input_event(AK::move(mouse));
    return succeed();
}

extern "C" int32_t elaris_ladybird_pinch_event(ElarisLadybirdView* handle, ElarisLadybirdPinchEvent const* event) {
    if (!handle || !event)
        return fail("view and pinch event are required");
    if (!on_owner_thread(handle->bridge))
        return fail("input must be sent on the initialization thread");
    if (!std::isfinite(event->scale_delta))
        return fail("pinch scale must be finite");

    // As Ladybird's Qt view sends a native zoom gesture.
    Web::PinchEvent pinch;
    pinch.position = {event->x, event->y};
    pinch.modifiers = to_modifiers(event->modifiers);
    pinch.scale_delta = event->scale_delta;
    pinch.continues_gesture = event->continues_gesture != 0;
    handle->view->enqueue_input_event(AK::move(pinch));
    return succeed();
}

extern "C" int32_t elaris_ladybird_file_drag_event(ElarisLadybirdView* handle, ElarisLadybirdFileDragType type,
                                                   int32_t x, int32_t y, int32_t modifiers, uint8_t const* paths,
                                                   size_t length) {
    if (!handle || (!paths && length))
        return fail("view and file drag paths are required");
    if (!on_owner_thread(handle->bridge))
        return fail("input must be sent on the initialization thread");
    if (type < ELARIS_LADYBIRD_FILE_DRAG_START || type > ELARIS_LADYBIRD_FILE_DRAG_DROP)
        return fail("unknown file drag type");

    auto position = Web::DevicePixelPoint{x, y};
    auto keys = to_modifiers(modifiers);
    auto send = [&](Web::DragEvent::Type kind, Vector<Web::HTML::SelectedFile> files = {}) {
        // As Ladybird's Qt view sends a drag from outside the app: the files travel with the start alone.
        handle->view->enqueue_input_event(Web::DragEvent{kind, position, position, Web::UIEvents::MouseButton::None,
                                                         Web::UIEvents::MouseButton::None, keys, AK::move(files),
                                                         nullptr});
    };
    auto start = [&] {
        Vector<Web::HTML::SelectedFile> files;
        auto list = AK::StringView{reinterpret_cast<char const*>(paths), length};
        for (auto path : list.split_view('\0')) {
            auto filename = AK::LexicalPath::basename(path);
            if (path.is_empty() || !Utf8View(filename).validate())
                continue;
            auto file = WebView::create_selected_file(AK::ByteString{path});
            if (!file.is_error())
                files.append(file.release_value());
        }
        if (handle->file_drag_started)
            send(Web::DragEvent::Type::DragEnd);
        handle->file_drag_started = true;
        send(Web::DragEvent::Type::DragStart, AK::move(files));
    };

    switch (type) {
    case ELARIS_LADYBIRD_FILE_DRAG_START:
        start();
        break;
    case ELARIS_LADYBIRD_FILE_DRAG_MOVE:
        if (!handle->file_drag_started)
            start();
        send(Web::DragEvent::Type::DragMove);
        break;
    case ELARIS_LADYBIRD_FILE_DRAG_END:
        if (handle->file_drag_started) {
            handle->file_drag_started = false;
            send(Web::DragEvent::Type::DragEnd);
        }
        break;
    case ELARIS_LADYBIRD_FILE_DRAG_DROP:
        if (!handle->file_drag_started)
            start();
        handle->file_drag_started = false;
        send(Web::DragEvent::Type::Drop);
        break;
    }
    return succeed();
}

extern "C" int32_t elaris_ladybird_key_event(ElarisLadybirdView* handle, ElarisLadybirdKeyEvent const* event) {
    if (!handle || !event)
        return fail("view and key event are required");
    if (!on_owner_thread(handle->bridge))
        return fail("input must be sent on the initialization thread");
    if (event->type != ELARIS_LADYBIRD_KEY_PRESS && event->type != ELARIS_LADYBIRD_KEY_RELEASE)
        return fail("unknown key event type");

    auto key = Web::UIEvents::KeyCode::Key_Invalid;
    u32 code_point = 0;
    switch (event->key) {
    case ELARIS_LADYBIRD_KEY_CHARACTER:
        key = Web::UIEvents::code_point_to_key_code(event->code_point);
        code_point = event->code_point;
        break;
    case ELARIS_LADYBIRD_KEY_RETURN:
        key = Web::UIEvents::KeyCode::Key_Return;
        code_point = '\n';
        break;
    case ELARIS_LADYBIRD_KEY_BACKSPACE:
        key = Web::UIEvents::KeyCode::Key_Backspace;
        break;
    case ELARIS_LADYBIRD_KEY_DELETE:
        key = Web::UIEvents::KeyCode::Key_Delete;
        break;
    case ELARIS_LADYBIRD_KEY_TAB:
        key = Web::UIEvents::KeyCode::Key_Tab;
        code_point = '\t';
        break;
    case ELARIS_LADYBIRD_KEY_ESCAPE:
        key = Web::UIEvents::KeyCode::Key_Escape;
        break;
    case ELARIS_LADYBIRD_KEY_LEFT:
        key = Web::UIEvents::KeyCode::Key_Left;
        break;
    case ELARIS_LADYBIRD_KEY_RIGHT:
        key = Web::UIEvents::KeyCode::Key_Right;
        break;
    case ELARIS_LADYBIRD_KEY_UP:
        key = Web::UIEvents::KeyCode::Key_Up;
        break;
    case ELARIS_LADYBIRD_KEY_DOWN:
        key = Web::UIEvents::KeyCode::Key_Down;
        break;
    case ELARIS_LADYBIRD_KEY_HOME:
        key = Web::UIEvents::KeyCode::Key_Home;
        break;
    case ELARIS_LADYBIRD_KEY_END:
        key = Web::UIEvents::KeyCode::Key_End;
        break;
    case ELARIS_LADYBIRD_KEY_PAGE_UP:
        key = Web::UIEvents::KeyCode::Key_PageUp;
        break;
    case ELARIS_LADYBIRD_KEY_INSERT:
        key = Web::UIEvents::KeyCode::Key_Insert;
        break;
    case ELARIS_LADYBIRD_KEY_PRINTSCREEN:
        key = Web::UIEvents::KeyCode::Key_PrintScreen;
        break;
    case ELARIS_LADYBIRD_KEY_SCROLLLOCK:
        key = Web::UIEvents::KeyCode::Key_ScrollLock;
        break;
    case ELARIS_LADYBIRD_KEY_PAUSE:
        key = Web::UIEvents::KeyCode::Key_PauseBreak;
        break;
    case ELARIS_LADYBIRD_KEY_SHIFTLEFT:
        key = Web::UIEvents::KeyCode::Key_LeftShift;
        break;
    case ELARIS_LADYBIRD_KEY_SHIFTRIGHT:
        key = Web::UIEvents::KeyCode::Key_RightShift;
        break;
    case ELARIS_LADYBIRD_KEY_CONTROLLEFT:
        key = Web::UIEvents::KeyCode::Key_LeftControl;
        break;
    case ELARIS_LADYBIRD_KEY_CONTROLRIGHT:
        key = Web::UIEvents::KeyCode::Key_RightControl;
        break;
    case ELARIS_LADYBIRD_KEY_ALTLEFT:
        key = Web::UIEvents::KeyCode::Key_LeftAlt;
        break;
    case ELARIS_LADYBIRD_KEY_ALTRIGHT:
        key = Web::UIEvents::KeyCode::Key_RightAlt;
        break;
    case ELARIS_LADYBIRD_KEY_SUPERLEFT:
        key = Web::UIEvents::KeyCode::Key_LeftSuper;
        break;
    case ELARIS_LADYBIRD_KEY_SUPERRIGHT:
        key = Web::UIEvents::KeyCode::Key_RightSuper;
        break;
    case ELARIS_LADYBIRD_KEY_PAGE_DOWN:
        key = Web::UIEvents::KeyCode::Key_PageDown;
        break;
    default:
        if (event->key < ELARIS_LADYBIRD_KEY_F1 || event->key > ELARIS_LADYBIRD_KEY_F12)
            return fail("unknown key");
        key = static_cast<Web::UIEvents::KeyCode>(static_cast<int>(Web::UIEvents::KeyCode::Key_F1) + event->key -
                                                  ELARIS_LADYBIRD_KEY_F1);
        break;
    }

    auto type = event->type == ELARIS_LADYBIRD_KEY_PRESS ? Web::KeyEvent::Type::KeyDown : Web::KeyEvent::Type::KeyUp;
    auto modifiers = to_modifiers(event->modifiers);
    // Shortcut chords (Ctrl or Command held) do not type their character.
    auto is_shortcut = (event->modifiers & (ELARIS_LADYBIRD_MOD_CTRL | ELARIS_LADYBIRD_MOD_SUPER)) != 0;
    auto should_insert_text = type == Web::KeyEvent::Type::KeyDown && code_point != 0 && !is_shortcut;
    handle->view->enqueue_input_event(
        Web::KeyEvent{type, key, modifiers, code_point, event->repeat != 0, should_insert_text, nullptr});
    return succeed();
}

extern "C" int32_t elaris_ladybird_set_focus(ElarisLadybirdView* handle, int32_t focused) {
    if (!handle)
        return fail("view is required");
    if (!on_owner_thread(handle->bridge))
        return fail("focus must change on the initialization thread");
    handle->view->set_has_system_focus(focused != 0);
    if (focused) {
        handle->bridge->focused_view = handle;
        if (extension_eligible(handle)) {
            handle->bridge->last_active_extension_view = handle;
            s_application->show_next_extension_prompt();
        }
    } else if (handle->bridge->focused_view == handle)
        handle->bridge->focused_view = nullptr;
    return succeed();
}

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
    if (handle->extension_owner.has_value())
        s_application->close_extension_popup(*handle->extension_owner);
    s_application->close_extension_popup(handle->view->view_id());

    // The host has already committed to removing this view. Keep its page alive just long
    // enough to run Ladybird's close path without raising a dialog for a removed tab.
    handle->passkeys->abandon();
    cancel_permissions(*handle);
    cancel_external_url(*handle);
    if (handle->bridge->focused_view == handle)
        handle->bridge->focused_view = nullptr;
    if (handle->bridge->last_active_extension_view == handle)
        handle->bridge->last_active_extension_view = nullptr;
    auto& views = handle->bridge->views;
    auto pending_child = [&] {
        return std::find_if(views.begin(), views.end(),
                            [handle](auto const* view) { return view->popup_source == handle; });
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
    }
    (void)close_private_downloads(*bridge);
    s_application->host = nullptr;
    delete bridge;
    s_application = nullptr;
    s_download_directory_override.clear();
}

extern "C" char const* elaris_ladybird_last_error(void) {
    return s_last_error.c_str();
}
