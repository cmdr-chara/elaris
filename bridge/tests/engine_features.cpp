// Checks engine behaviours that Elaris relies on: the bundled site compatibility rules load and override the user agent
// for the sites they name, a PDF opens in Ladybird's pdf.js viewer instead of downloading, and enabling content
// blocking starts a filter-list download even when background updates are disabled, and custom
// filters and imported lists reach Ladybird's content blocker.

#include <elaris_ladybird.h>

#include <AK/JsonValue.h>

#include <LibURL/Parser.h>
#include <LibWebCommon/HTML/ActivateTab.h>
#include <LibWebCommon/Loader/SiteCompatibility.h>
#include <LibWebCommon/Loader/UserAgent.h>
#include <LibWebView/Application.h>
#include <LibWebView/ExtensionRegistry.h>
#include <LibWebView/Settings.h>
#include <LibWebView/ViewImplementation.h>

#include <chrono>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <string>
#include <thread>
#include <utility>
#include <vector>

#include "dev_options.h"

namespace {

struct Events {
    std::string title;
    bool saw_viewer_title = false;
    bool downloaded = false;
    uint64_t serial{};
    uint64_t popup{};
    uint64_t source_request{};
    uint64_t activated{};
    uint64_t notice{};
    bool icon{};
    bool installed_icon{};
    bool popup_loaded{};
    bool popup_resized{};
    bool popup_sized{};
    bool expanded{};
    bool popup_copied{};
    bool picker_ready{};
    bool picker_copied{};
    bool login_filled{};
    bool page_wrote{};
    bool page_copied{};
    bool isolated_event{};
    int peeks{};
};

void on_event(void* context, ElarisLadybirdEvent const* event) {
    auto& events = *static_cast<Events*>(context);
    if (event->kind == ELARIS_LADYBIRD_SOURCE_TAB && event->view_id == 2)
        events.source_request = event->request_id;
    if (event->kind == ELARIS_LADYBIRD_ACTIVATE)
        events.activated = event->view_id;
    if (event->kind == ELARIS_LADYBIRD_EXTENSION_PROMPT && event->value == ELARIS_EXTENSION_NOTICE &&
        event->view_id == 2)
        events.notice = event->request_id;
    if (event->view_id >= 4 &&
        (event->kind == ELARIS_LADYBIRD_EXTENSION || event->kind == ELARIS_LADYBIRD_EXTENSION_PROMPT))
        events.isolated_event = true;
    if (event->kind == ELARIS_LADYBIRD_EXTENSION_PROMPT) {
        if (event->value == ELARIS_EXTENSION_NOTICE)
            std::cerr << event->text << '\n';
    }
    if (event->kind == ELARIS_LADYBIRD_EXTENSION && event->view_id == 0 && event->favicon_rgba) {
        if (event->selection && std::string_view(event->selection) == "toolbar@example.com")
            events.installed_icon = true;
    }
    if (event->kind == ELARIS_LADYBIRD_EXTENSION && event->view_id == 2) {
        events.serial = event->request_id;
        events.icon = event->favicon_rgba != nullptr;
    }
    if (event->kind == ELARIS_LADYBIRD_POPUP && event->value == 2 && std::string(event->text) == "Elaris fixture")
        events.popup = event->request_id;
    if (event->kind == ELARIS_LADYBIRD_EXTENSION_SIZE && event->view_id == 3)
        events.popup_sized = event->value >= 240 && event->request_id >= 128;
    if (event->kind == ELARIS_LADYBIRD_EXTENSION_SIZE && event->view_id == 3 && event->request_id == 240)
        events.expanded = true;
    if (event->kind == ELARIS_LADYBIRD_CLIPBOARD) {
        bool expected = event->value == 1 && std::string_view(event->text) == "fixture-π";
        if (event->view_id == 3)
            events.popup_copied = expected;
        if (event->view_id == 2 && event->value == 1)
            events.picker_copied = expected;
        if (event->view_id == 2 && event->value == 0)
            events.page_copied = std::string_view(event->text) == "web page";
    }
    if (event->kind == ELARIS_LADYBIRD_DOWNLOAD)
        events.downloaded = true;
    if (event->kind == ELARIS_LADYBIRD_PEEK)
        ++events.peeks;
    if (event->kind != ELARIS_LADYBIRD_TITLE)
        return;
    events.title = event->text ? event->text : "";
    events.popup_loaded |= events.title == "Extension popup";
    events.popup_resized |= events.title == "Popup resized";
    events.picker_ready |= events.title == "Picker ready";
    events.login_filled |= events.title == "Login filled";
    events.page_wrote |= events.title == "Page wrote";
    events.saw_viewer_title = events.saw_viewer_title || events.title == "PDF.js viewer";
}

bool check(int32_t result, char const* operation) {
    if (result == 0)
        return true;
    std::cerr << operation << " failed: " << elaris_ladybird_last_error() << '\n';
    return false;
}

// Applies the bundled rules to a page origin, the way a fetch from that page does.
bool user_agent_for(WebView::Application const& application, char const* page, String& user_agent) {
    auto url = URL::Parser::basic_parse(StringView(page, strlen(page)));
    if (!url.has_value())
        return false;
    auto data = Web::SiteCompatibilityData::from_json(application.site_compatibility_data());
    if (data.is_error())
        return false;
    auto origin = url->origin();
    user_agent = data.value().user_agent_for(origin, origin, Web::default_user_agent);
    return true;
}

bool site_compatibility_loads() {
    auto const& application = WebView::Application::the();
    String cnn_user_agent;
    String example_user_agent;
    if (!application.site_compatibility_data().is_array() ||
        application.site_compatibility_data().as_array().is_empty()) {
        std::cerr << "the bundled site compatibility data did not load\n";
        return false;
    }
    if (!user_agent_for(application, "https://cnn.com/", cnn_user_agent) ||
        !user_agent_for(application, "https://example.com/", example_user_agent)) {
        std::cerr << "could not apply the site compatibility data\n";
        return false;
    }
    if (cnn_user_agent.bytes_as_string_view().contains("Ladybird"sv)) {
        std::cerr << "cnn.com should hide Ladybird from its user agent\n";
        return false;
    }
    if (!example_user_agent.bytes_as_string_view().contains("Ladybird"sv)) {
        std::cerr << "example.com should keep Ladybird in its user agent\n";
        return false;
    }
    return true;
}

bool pdf_opens_in_viewer(ElarisLadybird* bridge, Events& events, std::string const& url) {
    ElarisLadybirdView* view = nullptr;
    if (!check(elaris_ladybird_create_view(bridge, 1, &view), "create view") ||
        !check(elaris_ladybird_resize(view, 800, 600, 1), "resize view") ||
        !check(elaris_ladybird_load(view, url.c_str()), "load PDF"))
        return false;

    auto deadline = std::chrono::steady_clock::now() + std::chrono::seconds(30);
    while (!(events.saw_viewer_title && events.title == "sample.pdf") && std::chrono::steady_clock::now() < deadline) {
        if (!check(elaris_ladybird_pump(bridge), "pump"))
            break;
        std::this_thread::sleep_for(std::chrono::milliseconds(5));
    }
    elaris_ladybird_destroy_view(view);

    if (events.downloaded) {
        std::cerr << "the PDF downloaded instead of opening in the viewer\n";
        return false;
    }
    if (!events.saw_viewer_title || events.title != "sample.pdf") {
        std::cerr << "the PDF viewer did not open the document; last title '" << events.title << "'\n";
        return false;
    }
    return true;
}

// Turns the content blocker on with two built-in lists, checks that missing lists start downloading, then turns it off
// and reads the engine's settings back each time.
bool content_blocker_settings_apply(ElarisLadybird* bridge) {
    auto& settings = WebView::Application::settings();
    auto lists_need_download =
        !WebView::Application::the().content_blocker_list_last_updated_at("easyList"sv).has_value() ||
        !WebView::Application::the().content_blocker_list_last_updated_at("easyPrivacy"sv).has_value();
    auto enabled_list = [&](StringView identifier) {
        auto list = settings.content_blocker_list(identifier);
        return list.has_value() && list.value().enabled;
    };
    if (!check(elaris_ladybird_set_content_blocking(bridge, 1, R"(["easyList","easyPrivacy"])"),
               "enable content blocking"))
        return false;
    if (!settings.content_blocker_enabled() || !enabled_list("easyList"sv) || !enabled_list("easyPrivacy"sv) ||
        enabled_list("fanboySocial"sv)) {
        std::cerr << "the engine did not apply the enabled content blocker lists\n";
        return false;
    }
    if (lists_need_download && !WebView::Application::the().content_blocker_list_update_in_progress()) {
        std::cerr << "enabling content blocking did not start downloading missing filter lists\n";
        return false;
    }
    if (elaris_ladybird_set_content_blocking(bridge, 1, "{") == 0) {
        std::cerr << "malformed content blocker lists unexpectedly succeeded\n";
        return false;
    }
    if (!check(elaris_ladybird_set_content_blocking(bridge, 0, "[]"), "disable content blocking"))
        return false;
    if (settings.content_blocker_enabled() || enabled_list("easyList"sv)) {
        std::cerr << "disabling content blocking did not reach the engine\n";
        return false;
    }
    return true;
}

bool custom_content_blocker_filters_apply(ElarisLadybird* bridge) {
    auto& settings = WebView::Application::settings();
    if (!check(elaris_ladybird_set_custom_content_blocker_filters(bridge, "||ads.example^"),
               "set custom content blocker filters"))
        return false;
    if (settings.custom_content_blocker_filters() != "||ads.example^"sv) {
        std::cerr << "the engine did not apply the custom filters\n";
        return false;
    }
    if (!check(elaris_ladybird_import_content_blocker_list(bridge, "Elaris test list", "||local-ads.example^"),
               "import local content blocker list"))
        return false;
    String imported_identifier;
    for (auto const& list : settings.content_blocker_lists())
        if (!list.built_in && list.name == "Elaris test list"sv)
            imported_identifier = list.identifier;
    if (imported_identifier.is_empty()) {
        std::cerr << "the local filter list was not added to Ladybird's settings\n";
        return false;
    }
    char* list_json = nullptr;
    if (!check(elaris_ladybird_content_blocker_lists(bridge, &list_json), "read custom content blocker lists"))
        return false;
    bool listed = list_json && std::string(list_json).find("Elaris test list") != std::string::npos;
    elaris_ladybird_free_string(list_json);
    if (!listed) {
        std::cerr << "the imported list was not visible to Elaris\n";
        return false;
    }
    if (!check(elaris_ladybird_set_content_blocking(bridge, 1, R"(["easyList","easyPrivacy"])"),
               "enable content blocking with the imported list"))
        return false;
    auto imported = settings.content_blocker_list(imported_identifier);
    if (!imported.has_value() || !imported->enabled) {
        std::cerr << "enabling built-in filters disabled the imported list\n";
        return false;
    }
    if (!check(elaris_ladybird_set_content_blocking(bridge, 0, "[]"), "disable content blocking with imported list"))
        return false;
    imported = settings.content_blocker_list(imported_identifier);
    if (!imported.has_value() || !imported->enabled) {
        std::cerr << "disabling content blocking disabled the imported list\n";
        return false;
    }
    if (!check(elaris_ladybird_remove_content_blocker_list(bridge, imported_identifier.to_byte_string().characters()),
               "remove local content blocker list"))
        return false;
    if (settings.content_blocker_list(imported_identifier).has_value()) {
        std::cerr << "the imported list remained in Ladybird settings after removal\n";
        return false;
    }
    return true;
}

// An extension's frame is an overlay, so it stays transparent over a page of another color scheme. Ladybird gives a
// frame of a different scheme than the element that embeds it an opaque backdrop, which painted a white box behind a
// password manager's prompt on a dark site.
bool extension_frame_is_transparent(ElarisLadybird* bridge, ElarisLadybirdView* tab) {
    auto extension = WebView::Application::extension_registry().find_by_id("toolbar@example.com"sv);
    if (!extension) {
        std::cerr << "the fixture extension is not loaded\n";
        return false;
    }
    auto frame_url = URL::Parser::basic_parse(extension->base_url().serialize()).value().complete_url("frame.html"sv);
    std::string page =
        "data:text/html,<html style=\"color-scheme:dark;background:rgb(0,128,255)\"><body style=\"margin:0\">"
        "<iframe src=\"" +
        std::string(frame_url->serialize().to_byte_string().characters()) +
        "\" style=\"position:fixed;left:0;top:0;width:100px;height:100px;border:0\"></iframe>";
    if (!check(elaris_ladybird_resize(tab, 200, 200, 1.0), "resize") ||
        !check(elaris_ladybird_load(tab, page.c_str()), "load page"))
        return false;
    auto pixel = [&](int x, int y, uint8_t* rgb) {
        ElarisLadybirdFrame frame{};
        if (elaris_ladybird_frame(tab, &frame) != 0 || frame.width != 200 || frame.height != 200 ||
            frame.format != ELARIS_LADYBIRD_PIXEL_FORMAT_RGBA8)
            return false;
        std::vector<uint8_t> rgba(static_cast<size_t>(frame.stride) * frame.height);
        if (elaris_ladybird_copy_frame(tab, rgba.data(), rgba.size()) != 0)
            return false;
        std::memcpy(rgb, &rgba[(static_cast<size_t>(y) * frame.width + x) * 4], 3);
        return true;
    };
    // The frame has painted once its marker shows, and the page around it once its blue does.
    auto deadline = std::chrono::steady_clock::now() + std::chrono::seconds(15);
    uint8_t marker[3]{}, nested[3]{}, outside[3]{}, inside[3]{};
    while (std::chrono::steady_clock::now() < deadline) {
        if (!check(elaris_ladybird_pump(bridge), "pump"))
            return false;
        if (pixel(5, 5, marker) && pixel(25, 5, nested) && pixel(150, 150, outside) && marker[0] == 255 &&
            marker[1] == 0 && nested[0] == 0 && nested[1] == 255 && nested[2] == 0 && outside[2] == 255 &&
            pixel(50, 50, inside))
            break;
        std::this_thread::sleep_for(std::chrono::milliseconds(5));
    }
    if (marker[0] != 255 || outside[2] != 255) {
        std::cerr << "the extension frame never painted\n";
        return false;
    }
    // The sandboxed frame inside it has an opaque origin, yet loads its script from the same extension.
    if (nested[0] != 0 || nested[1] != 255 || nested[2] != 0) {
        std::cerr << "the sandboxed extension frame could not load its own script\n";
        return false;
    }
    if (inside[0] != 0 || inside[1] != 128 || inside[2] != 255) {
        std::cerr << "the extension frame hides the page behind an opaque backdrop: " << int(inside[0]) << ','
                  << int(inside[1]) << ',' << int(inside[2]) << '\n';
        return false;
    }
    return true;
}

// A Shift-click on a link opens it in Peek, and only there: the page the link is on stays where it is. A plain click
// follows the link, which shows the page notices that.
bool shift_click_peeks_without_following(ElarisLadybird* bridge, Events& events, ElarisLadybirdView* tab) {
    std::string const page =
        "data:text/html,<title>start</title><body style=\"margin:0\"><a href=\"%23next\" style=\"display:block;"
        "width:100px;height:100px\">link</a><script>addEventListener('hashchange',()=>document.title='followed')"
        "</script>";
    auto settle = [&](char const* title) {
        auto deadline = std::chrono::steady_clock::now() + std::chrono::seconds(15);
        while (events.title != title && std::chrono::steady_clock::now() < deadline) {
            if (!check(elaris_ladybird_pump(bridge), "pump"))
                return false;
            std::this_thread::sleep_for(std::chrono::milliseconds(5));
        }
        return events.title == title;
    };
    auto click = [&](int32_t modifiers) {
        ElarisLadybirdMouseEvent press{};
        press.type = ELARIS_LADYBIRD_MOUSE_DOWN;
        press.x = 20;
        press.y = 20;
        press.button = ELARIS_LADYBIRD_BUTTON_PRIMARY;
        press.buttons = ELARIS_LADYBIRD_BUTTON_PRIMARY;
        press.modifiers = modifiers;
        press.click_count = 1;
        auto release = press;
        release.type = ELARIS_LADYBIRD_MOUSE_UP;
        release.buttons = 0;
        return check(elaris_ladybird_mouse_event(tab, &press), "press") &&
               check(elaris_ladybird_mouse_event(tab, &release), "release");
    };
    auto pump_for = [&](std::chrono::milliseconds duration) {
        auto end = std::chrono::steady_clock::now() + duration;
        while (std::chrono::steady_clock::now() < end) {
            if (!check(elaris_ladybird_pump(bridge), "pump"))
                return false;
            std::this_thread::sleep_for(std::chrono::milliseconds(5));
        }
        return true;
    };
    events.peeks = 0;
    if (!check(elaris_ladybird_resize(tab, 200, 200, 1.0), "resize") ||
        !check(elaris_ladybird_load(tab, page.c_str()), "load link page") || !settle("start") ||
        !pump_for(std::chrono::milliseconds(300)) || !click(ELARIS_LADYBIRD_MOD_SHIFT) ||
        !pump_for(std::chrono::seconds(2)))
        return false;
    if (events.peeks != 1) {
        std::cerr << "a Shift-click did not open Peek exactly once: " << events.peeks << '\n';
        return false;
    }
    if (events.title != "start") {
        std::cerr << "a Shift-click on a link also followed it in the page it is on\n";
        return false;
    }
    if (!click(0) || !settle("followed")) {
        std::cerr << "a plain click did not follow the link\n";
        return false;
    }
    return true;
}

bool extension_lifecycle(ElarisLadybird*& bridge, Events& events, char const* package, char const* resources,
                         std::string const& profile) {
    auto wait = [&](bool const& condition, char const* step) {
        auto deadline = std::chrono::steady_clock::now() + std::chrono::seconds(10);
        while (!condition && std::chrono::steady_clock::now() < deadline) {
            if (!check(elaris_ladybird_pump(bridge), "pump"))
                break;
            std::this_thread::sleep_for(std::chrono::milliseconds(5));
        }
        if (!condition)
            std::cerr << step << " failed, last title " << events.title << '\n';
        return condition;
    };
    ElarisLadybirdView* tab{};
    if (!check(elaris_ladybird_create_view(bridge, 2, &tab), "create tab"))
        return false;
    // The extensions page installs through one call that answers with the list and what the user is asked.
    auto manage = [&](ElarisExtensionManagement action, char const* argument, uint64_t request) {
        char* text{};
        if (!check(elaris_ladybird_manage_extensions(bridge, action, argument, request, &text), "manage extensions"))
            return std::string{};
        std::string json = text;
        elaris_ladybird_free_string(text);
        return json;
    };
    auto request_of = [](std::string const& json) -> uint64_t {
        auto prompt = json.find("\"kind\":\"install\"");
        auto request = json.find("\"request\":", prompt);
        return prompt == std::string::npos || request == std::string::npos ? 0 : std::stoull(json.substr(request + 10));
    };
    auto install = [&](ElarisExtensionManagement answer) {
        auto asked = request_of(manage(ELARIS_EXTENSION_INSTALL, package, 0));
        if (!asked)
            return false;
        auto done = manage(answer, nullptr, asked);
        // An answered install is not asked again.
        return !done.empty() && done.find("\"prompt\"") == std::string::npos;
    };
    if (!check(elaris_ladybird_set_visible(tab, 0), "hide tab") || !install(ELARIS_EXTENSION_ANSWER_DECLINE) ||
        events.serial || !install(ELARIS_EXTENSION_ANSWER_ACCEPT) || events.serial ||
        !wait(events.installed_icon, "installed icon while the web tab is hidden") ||
        !check(elaris_ladybird_set_visible(tab, 1), "show tab") || !wait(events.icon, "toolbar icon"))
        return false;
    // An install that nobody answers is declined, so the web can't install one, and a bad package is a notice.
    auto missing = manage(ELARIS_EXTENSION_INSTALL, "/nonexistent/extension.xpi", 0);
    if (missing.find("\"kind\":\"notice\"") == std::string::npos || request_of(missing))
        return false;
    // The list names the extension with what it may do, and a disabled one still lists, to enable again.
    auto listed = manage(ELARIS_EXTENSION_LIST, nullptr, 0);
    if (listed.find("\"enabled\":true") == std::string::npos || listed.find("\"permissions\"") == std::string::npos)
        return false;
    elaris_ladybird_destroy_view(tab);
    elaris_ladybird_destroy(bridge);
    bridge = nullptr;
    events = {};
    // Keep the installed package and UUID, but restore the legacy list without package approval.
    namespace fs = std::filesystem;
    auto directory = fs::path(profile) / "data" / "Extensions";
    auto packages = fs::directory_iterator(directory / "Installed");
    if (packages == fs::directory_iterator{})
        return false;
    auto uuid = packages->path().stem().string();
    std::ofstream legacy(directory / "InstalledExtensions.json");
    legacy << R"({"extensions":[{"id":"toolbar@example.com","name":"Elaris fixture","version":"1","uuid":")" << uuid
           << R"(","enabled":true}]})";
    legacy.close();
    if (!legacy || !check(elaris_ladybird_create(resources, profile.c_str(), on_event, &events, &bridge), "upgrade") ||
        !check(elaris_ladybird_create_view(bridge, 2, &tab), "tab after upgrade"))
        return false;
    auto blocked = [](std::string const& json) {
        return json.find("\"can_review\":true") != std::string::npos &&
               json.find("\"loaded\":false") != std::string::npos &&
               json.find("\"load_error\":\"Review this extension before it can run.") != std::string::npos;
    };
    auto review = [&] { return request_of(manage(ELARIS_EXTENSION_REVIEW, "toolbar@example.com", 0)); };
    if (!blocked(manage(ELARIS_EXTENSION_LIST, nullptr, 0)) || events.serial)
        return false;
    auto declined = review();
    if (!declined || !blocked(manage(ELARIS_EXTENSION_ANSWER_DECLINE, nullptr, declined)) || events.serial)
        return false;
    auto accepted = review();
    if (!accepted || events.serial ||
        manage(ELARIS_EXTENSION_ANSWER_ACCEPT, nullptr, accepted).find("\"loaded\":true") == std::string::npos ||
        !wait(events.icon, "reviewed icon"))
        return false;
    elaris_ladybird_destroy_view(tab);
    elaris_ladybird_destroy(bridge);
    bridge = nullptr;
    events = {};
    if (!check(elaris_ladybird_create(resources, profile.c_str(), on_event, &events, &bridge), "restart") ||
        !check(elaris_ladybird_create_view(bridge, 2, &tab), "new tab after restart") ||
        !wait(events.icon, "restored icon"))
        return false;

    // The same load serial gives neither a private view nor a different persistent session an action.
    auto root = fs::path(profile) / "other";
    fs::create_directories(root);
    fs::permissions(root, fs::perms::owner_all);
    uint64_t session{};
    ElarisLadybirdView* other{};
    ElarisLadybirdView* private_tab{};
    if (!check(elaris_ladybird_create_private_view(bridge, 4, &private_tab), "private tab") ||
        !check(elaris_ladybird_open_session_at(bridge, (root / "Identity-data").c_str(),
                                               (root / "Identity-cache").c_str(), &session),
               "other session") ||
        !check(elaris_ladybird_session_view(bridge, session, 5, &other), "other tab") || events.isolated_event ||
        elaris_ladybird_extension(private_tab, ELARIS_EXTENSION_CLICK, events.serial) == 0 ||
        elaris_ladybird_extension(other, ELARIS_EXTENSION_REMOVE, events.serial) == 0)
        return false;
    elaris_ladybird_destroy_view(private_tab);
    elaris_ladybird_destroy_view(other);

    ElarisLadybirdView* popup{};
    if (!check(elaris_ladybird_extension(tab, ELARIS_EXTENSION_CLICK, events.serial), "click extension") ||
        !events.popup ||
        !check(elaris_ladybird_adopt_popup(bridge, 2, events.popup, 3, &popup), "adopt extension popup") || !popup ||
        !wait(events.popup_loaded, "popup page") || !wait(events.popup_sized, "popup size"))
        return false;
    ElarisLadybirdMouseEvent press{};
    press.type = ELARIS_LADYBIRD_MOUSE_DOWN;
    press.x = 20;
    press.y = 10;
    press.button = ELARIS_LADYBIRD_BUTTON_PRIMARY;
    press.buttons = ELARIS_LADYBIRD_BUTTON_PRIMARY;
    press.click_count = 1;
    auto release = press;
    release.type = ELARIS_LADYBIRD_MOUSE_UP;
    release.buttons = 0;
    if (!check(elaris_ladybird_resize(popup, 240, 128, 1), "size popup to fit its content") ||
        !wait(events.popup_resized, "popup viewport") || !check(elaris_ladybird_set_focus(popup, 1), "focus popup") ||
        !check(elaris_ladybird_mouse_event(popup, &press), "press") ||
        !check(elaris_ladybird_mouse_event(popup, &release), "release") ||
        !wait(events.expanded, "resize after click") || !wait(events.popup_copied, "extension popup clipboard write"))
        return false;
    // A background page has no related view. Focus is still on the popup.
    auto& app = WebView::Application::the();
    auto opened = app.open_blank_new_tab(Web::HTML::ActivateTab::Yes, nullptr, WebView::Application::MayBePrivate::No);
    ElarisLadybirdView* child{};
    if (!opened.has_value() || !events.source_request ||
        !check(elaris_ladybird_adopt_popup(bridge, 2, events.source_request, 6, &child), "adopt background tab") ||
        !opened->on_activate_tab_and_window)
        return false;
    opened->on_activate_tab_and_window();
    if (events.activated != 6)
        return false;
    elaris_ladybird_destroy_view(child);
    app.show_extension_notice("Fixture"_string, "First"_string);
    auto first = events.notice;
    app.show_extension_notice("Fixture"_string, "Second"_string);
    if (!first || events.notice != first || elaris_ladybird_extension(tab, ELARIS_EXTENSION_DISMISS, first) ||
        events.notice == first || elaris_ladybird_extension(tab, ELARIS_EXTENSION_DISMISS, events.notice))
        return false;
    elaris_ladybird_destroy_view(popup);
    auto login = fs::path(profile) / "login.html";
    std::ofstream(login) << R"(<form><input name="username"><input name="password" type="password"></form>
        <script>
            const values = {};
            document.addEventListener("input", ({target}) => values[target.name] = target.value);
            document.addEventListener("change", () => {
                if (values.username === "example" && values.password === "fixture")
                    document.title = "Login filled";
            });
            document.addEventListener("click", async () => {
                await navigator.clipboard.writeText("web page");
                document.title = "Page wrote";
            });
        </script>)";
    if (!check(elaris_ladybird_set_focus(tab, 1), "focus login tab") ||
        !check(elaris_ladybird_resize(tab, 400, 300, 1), "resize login tab") ||
        !check(elaris_ladybird_load(tab, ("file://" + login.string()).c_str()), "load login") ||
        !wait(events.picker_ready, "inline login picker") ||
        !check(elaris_ladybird_mouse_event(tab, &press), "press login") ||
        !check(elaris_ladybird_mouse_event(tab, &release), "choose login") ||
        !wait(events.picker_copied, "inline extension clipboard write") ||
        !wait(events.login_filled, "fill username and password") ||
        !check(elaris_ladybird_mouse_event(tab, &press), "press page") ||
        !check(elaris_ladybird_mouse_event(tab, &release), "click page") ||
        !wait(events.page_wrote, "ordinary page clipboard write") ||
        !wait(events.page_copied, "forward page copy to host") || !events.picker_copied)
        return false;
    if (!extension_frame_is_transparent(bridge, tab) || !shift_click_peeks_without_following(bridge, events, tab))
        return false;
    auto removed = check(elaris_ladybird_extension(tab, ELARIS_EXTENSION_REMOVE, events.serial), "remove extension") &&
                   !events.serial;
    elaris_ladybird_destroy_view(tab);
    return removed;
}

} // namespace

int main(int argc, char** argv) {
    apply_dev_options_from_environment();
    if (argc != 5) {
        std::cerr << "usage: elaris_ladybird_engine_features RESOURCE_DIR PROFILE_DIR PDF_FILE EXTENSION\n";
        return 2;
    }

    Events events;
    ElarisLadybird* bridge = nullptr;
    auto profile_dir = std::filesystem::absolute(argv[2]).string();
    // Restore disabled metadata without trying to execute a missing package.
    auto extension_dir = std::filesystem::path(profile_dir) / "data" / "Extensions";
    std::filesystem::create_directories(extension_dir);
    std::ofstream metadata(extension_dir / "InstalledExtensions.json");
    metadata << R"({"extensions":[{"id":"fixture@example.com","enabled":false,)"
                R"("uuid":"c4ccfc3f-bc74-45d1-94b8-37410ef506c3"}]})";
    metadata.close();
    if (!metadata)
        return 1;
    if (!check(elaris_ladybird_create(argv[1], profile_dir.c_str(), on_event, &events, &bridge), "initialize"))
        return 1;
    // The fixture package is unsigned, and the pinned engine rejects those unless this is on. The setting is
    // saved in the profile, so the restart in the lifecycle test keeps it.
    constexpr auto unsigned_extensions = WebView::ConfigVariableID::AllowUnsignedExtensions;
    WebView::Application::settings().set_config_variable(unsigned_extensions, JsonValue{true});

    auto pdf_url = "file://" + std::filesystem::absolute(argv[3]).string();
    auto installed = WebView::Application::extension_registry().installed();
    bool restored = installed.size() == 1 && !installed.first().enabled && !installed.first().is_loaded;
    if (!restored)
        std::cerr << "the disabled extension was not restored safely\n";
    bool passed = restored && site_compatibility_loads() && pdf_opens_in_viewer(bridge, events, pdf_url) &&
                  content_blocker_settings_apply(bridge) && custom_content_blocker_filters_apply(bridge) &&
                  extension_lifecycle(bridge, events, argv[4], argv[1], profile_dir);
    elaris_ladybird_destroy(bridge);
    std::filesystem::remove_all(profile_dir);
    return passed ? 0 : 1;
}
