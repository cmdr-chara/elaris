// SPDX-License-Identifier: GPL-3.0-only
// Included after create_view so extension popups can use the same adoption path as web popups.

static bool extension_session(ElarisLadybirdView const& handle) {
    return &handle.view->session() == &WebView::Application::default_session();
}

static bool extension_eligible(ElarisLadybirdView const* handle) {
    return handle && handle->id && extension_session(*handle) && !handle->view->is_extension_popup();
}

void ElarisApplication::send_extensions(ElarisLadybirdView& handle) {
    if (!extension_eligible(&handle))
        return;
    handle.extensions_dirty = false;
    emit(&handle, ELARIS_LADYBIRD_EXTENSION);
    for (auto const& extension : extension_registry().extensions()) {
        if (!extension->is_loaded())
            continue;
        auto state = extension->action_state(handle.view->view_id());
        auto name = extension->name().to_byte_string();
        auto serial = extension->load_serial();
        if (state.has_value() && state->icon_serial && state->icon_width <= 256 && state->icon_height <= 256 &&
            state->icon_rgba.size() == state->icon_width * state->icon_height * 4) {
            auto bitmap =
                Gfx::Bitmap::create(Gfx::BitmapFormat::RGBA8888, Gfx::AlphaType::Unpremultiplied,
                                    {static_cast<int>(state->icon_width), static_cast<int>(state->icon_height)});
            if (!bitmap.is_error()) {
                for (u32 y = 0; y < state->icon_height; ++y)
                    memcpy(bitmap.value()->scanline_u8(y), state->icon_rgba.offset_pointer(y * state->icon_width * 4),
                           state->icon_width * 4);
                emit_bitmap(&handle, ELARIS_LADYBIRD_EXTENSION, bitmap.value().ptr(), serial, name.characters(),
                            state->enabled);
                continue;
            }
        }
        auto icon = extension_icons.icon_of(*extension);
        emit_bitmap(&handle, ELARIS_LADYBIRD_EXTENSION, icon.has_value() ? icon->bitmap() : nullptr, serial,
                    name.characters(), state.has_value() ? state->enabled : extension->options_url().has_value());
    }
}

void ElarisApplication::extensions_did_change() {
    if (!host)
        return;
    Vector<u64> loads;
    for (auto const& extension : extension_registry().extensions())
        if (extension->is_loaded())
            loads.append(extension->load_serial());
    extension_icons.keep_only(loads);
    permission_cache.clear();
    for (auto* handle : host->views) {
        if (!extension_eligible(handle))
            continue;
        if (handle->view->is_current_tab_of_window())
            send_extensions(*handle);
        else
            handle->extensions_dirty = true;
    }
}

ElarisLadybirdView* ElarisApplication::extension_target() const {
    if (!host)
        return nullptr;
    if (extension_eligible(host->focused_view))
        return host->focused_view;
    if (extension_eligible(host->last_active_extension_view))
        return host->last_active_extension_view;
    for (auto* handle : host->views)
        if (extension_eligible(handle))
            return handle;
    return nullptr;
}

// Permission requests and notices belong to the page the user is on. An install is answered only by the extensions
// page, through elaris_ladybird_manage_extensions(), so a page of the web can never raise one.
void ElarisApplication::prompt_extension(ElarisExtensionPrompt kind, u64 request, String const& message) {
    extension_prompts.push_back({kind, request, message});
    show_next_extension_prompt();
}

void ElarisApplication::show_next_extension_prompt() {
    while (!extension_prompts.empty()) {
        auto* handle = extension_target();
        if (handle && handle->extension_prompt)
            return;
        auto prompt = AK::move(extension_prompts.front());
        extension_prompts.pop_front();
        if (!handle) {
            if (prompt.kind == ELARIS_EXTENSION_PERMISSION)
                answer_extension_permission_prompt(prompt.request, false);
            continue;
        }
        handle->extension_prompt = prompt.kind;
        handle->extension_request = prompt.request;
        handle->extension_token = ++host->next_request;
        emit(handle, ELARIS_LADYBIRD_EXTENSION_PROMPT, prompt.message.to_byte_string().characters(), prompt.kind,
             handle->extension_token);
        return;
    }
}

void ElarisApplication::clear_extension_prompts() {
    while (!extension_prompts.empty()) {
        auto prompt = AK::move(extension_prompts.front());
        extension_prompts.pop_front();
        if (prompt.kind == ELARIS_EXTENSION_PERMISSION)
            answer_extension_permission_prompt(prompt.request, false);
    }
}

static void append_permissions(StringBuilder& text, Vector<WebView::ExtensionPermissionGroup> const& groups) {
    for (auto const& group : groups) {
        text.appendff("\n\n{}", group.heading);
        for (auto const& line : group.lines)
            text.appendff("\n• {}", line);
    }
}

void ElarisApplication::show_extension_install_prompt(WebView::ExtensionInstallPrompt const& prompt) {
    StringBuilder text;
    text.appendff("{}\n{}\n\n{}", prompt.title, prompt.version_line, prompt.intro);
    append_permissions(text, prompt.groups);
    if (prompt.kept_intro.has_value())
        text.appendff("\n\n{}", *prompt.kept_intro);
    append_permissions(text, prompt.kept_groups);
    text.appendff("\n\n{}", prompt.notice);
    if (!manager_prompt) {
        answer_extension_install(prompt.request_id, false);
        return;
    }
    *manager_prompt = {true, prompt.request_id, text.to_string_without_validation(), true};
}

void ElarisApplication::show_extension_permission_prompt(WebView::ExtensionPermissionPrompt const& prompt) {
    StringBuilder text;
    text.appendff("{}\n\n{}", prompt.title, prompt.intro);
    append_permissions(text, prompt.groups);
    prompt_extension(ELARIS_EXTENSION_PERMISSION, prompt.request_id, text.to_string_without_validation());
}

void ElarisApplication::close_extension_permission_prompt(u64 request) {
    std::erase_if(extension_prompts, [request](auto const& prompt) {
        return prompt.kind == ELARIS_EXTENSION_PERMISSION && prompt.request == request;
    });
    if (!host)
        return;
    for (auto* handle : host->views) {
        if (handle->extension_prompt == ELARIS_EXTENSION_PERMISSION && handle->extension_request == request) {
            handle->extension_prompt = ELARIS_EXTENSION_CLOSED;
            emit(handle, ELARIS_LADYBIRD_EXTENSION_PROMPT, {}, 0, handle->extension_token);
            show_next_extension_prompt();
            return;
        }
    }
}

void ElarisApplication::show_extension_notice(String const& title, String const& text) {
    auto message = MUST(String::formatted("{}\n\n{}", title, text));
    if (!manager_prompt) {
        prompt_extension(ELARIS_EXTENSION_NOTICE, 0, message);
        return;
    }
    // The first thing that went wrong is the cause of what follows it.
    if (!manager_prompt->active)
        *manager_prompt = {false, 0, message, true};
}

class ElarisExtensionPopup final : public WebView::ExtensionPopup {
  public:
    ElarisExtensionPopup(ElarisLadybirdView& child, u64 owner, String id)
        : ExtensionPopup(owner, AK::move(id)), m_child(child) {
        child.extension_owner = owner;
        attach_to_view();
    }
    ~ElarisExtensionPopup() override {
        m_child.extension_owner.clear();
        m_child.popup_closed = true;
        emit(&m_child, ELARIS_LADYBIRD_POPUP_CLOSED);
    }
    WebView::ViewImplementation& view() override {
        return *m_child.view;
    }
    void did_resize(Gfx::IntSize size) override {
        if (m_child.id)
            emit(&m_child, ELARIS_LADYBIRD_EXTENSION_SIZE, {}, size.width(), size.height());
    }

  private:
    ElarisLadybirdView& m_child;
};

AK::OwnPtr<WebView::ExtensionPopup> ElarisApplication::create_extension_popup(WebView::ViewImplementation& owner,
                                                                              String id) {
    if (!host || !host->callback)
        return {};
    for (auto* handle : host->views) {
        if (handle->view.ptr() != &owner || !handle->id || !extension_session(*handle))
            continue;
        ElarisLadybirdView* child{};
        if (create_view(host, 0, owner.session(), &child, nullptr, &owner) != 0)
            return {};
        child->popup_source = handle;
        child->popup_request = ++host->next_request;
        auto extension = extension_registry().find_by_id(id);
        emit(handle, ELARIS_LADYBIRD_POPUP, extension ? extension->name().to_byte_string().characters() : "", 2,
             child->popup_request);
        return AK::make<ElarisExtensionPopup>(*child, owner.view_id(), AK::move(id));
    }
    return {};
}

extern "C" int32_t elaris_ladybird_extension(ElarisLadybirdView* handle, int32_t action, uint64_t token) {
    if (!handle || !on_owner_thread(handle->bridge) || !extension_session(*handle))
        return fail("invalid extension session");
    auto& app = *s_application;
    if (action == ELARIS_EXTENSION_CLICK || action == ELARIS_EXTENSION_REMOVE) {
        for (auto const& extension : app.extension_registry().extensions()) {
            if (!extension->is_loaded() || extension->load_serial() != token)
                continue;
            auto id = extension->id();
            if (action == ELARIS_EXTENSION_REMOVE) {
                app.remove_installed_extension(id);
                return succeed();
            }
            if (extension_eligible(handle))
                handle->bridge->last_active_extension_view = handle;
            auto& tab = *handle->view;
            auto result = extension->action_state(tab.view_id()).has_value()
                              ? WebView::ExtensionActions::click(tab, id)
                              : WebView::ExtensionActions::open_options_page(tab, id);
            if (result.is_error())
                app.show_extension_notice(extension->name(), result.error());
            return succeed();
        }
        return succeed();
    }
    if (!handle->extension_prompt || token != handle->extension_token)
        return succeed();
    auto kind = std::exchange(handle->extension_prompt, ELARIS_EXTENSION_CLOSED);
    auto request = handle->extension_request;
    if (kind == ELARIS_EXTENSION_PERMISSION)
        app.answer_extension_permission_prompt(request, action == ELARIS_EXTENSION_ACCEPT);
    app.show_next_extension_prompt();
    return succeed();
}

static RefPtr<WebView::Extension> extension_with_options_page(StringView id) {
    for (auto const& extension : WebView::Application::extension_registry().extensions())
        if (extension->is_loaded() && extension->id() == id && extension->options_url().has_value())
            return extension;
    return {};
}

AK::JsonArray ElarisApplication::installed_extensions_json() {
    auto previous = AK::move(permission_cache);
    AK::JsonArray extensions;
    auto& registry = WebView::Application::extension_registry();
    for (auto const& extension : registry.installed()) {
        AK::JsonObject object;
        object.set("id"sv, extension.id);
        object.set("name"sv, extension.name);
        object.set("version"sv, extension.version);
        object.set("enabled"sv, extension.enabled);
        object.set("loaded"sv, extension.is_loaded);
        object.set("update_pending"sv, extension.is_update_pending);
        object.set("removal_pending"sv, extension.removed || extension.is_removal_pending);
        object.set("has_options"sv, extension_with_options_page(extension.id) != nullptr);
        // The page shows what the extension may do as the engine words it. An extension whose package can't be read
        // lists none, and the page says so.
        auto cached = previous.take(extension.id);
        if (!cached.has_value() || cached->version != extension.version ||
            cached->update_pending != extension.is_update_pending) {
            cached = CachedPermissions{extension.version, extension.is_update_pending, {}};
            auto groups = registry.installed_permissions(extension.id);
            if (groups.is_error())
                warnln("Could not read the permissions of the extension {}: {}", extension.id, groups.error());
            else
                cached->groups = groups.release_value();
        }
        if (cached->groups.has_value()) {
            AK::JsonArray permissions;
            for (auto const& group : *cached->groups) {
                AK::JsonObject entry;
                entry.set("heading"sv, group.heading);
                AK::JsonArray lines;
                for (auto const& line : group.lines)
                    lines.must_append(line);
                entry.set("lines"sv, AK::move(lines));
                permissions.must_append(AK::move(entry));
            }
            object.set("permissions"sv, AK::move(permissions));
            permission_cache.set(extension.id, cached.release_value());
        }
        extensions.must_append(AK::move(object));
    }
    return extensions;
}

extern "C" int32_t elaris_ladybird_manage_extensions(ElarisLadybird* bridge, int32_t action, char const* argument,
                                                     uint64_t request, char** out_json) {
    if (!bridge || !s_application || !on_owner_thread(bridge) || !out_json)
        return fail("managing extensions requires the bridge owner thread");
    auto& app = *s_application;
    StringView target = argument ? StringView(argument, strlen(argument)) : StringView{};
    ElarisApplication::ManagerPrompt prompt;
    app.manager_prompt = &prompt;
    switch (action) {
    case ELARIS_EXTENSION_LIST:
        break;
    case ELARIS_EXTENSION_ENABLE:
    case ELARIS_EXTENSION_DISABLE:
        app.set_installed_extension_enabled(target, action == ELARIS_EXTENSION_ENABLE);
        break;
    case ELARIS_EXTENSION_UNINSTALL:
        app.permission_cache.clear();
        app.remove_installed_extension(target);
        break;
    case ELARIS_EXTENSION_OPTIONS: {
        auto extension = extension_with_options_page(target);
        // The tab for the options page opens from a page of the same session, as an extension's own call does.
        auto* opener = app.extension_target();
        if (!extension || !opener) {
            app.show_extension_notice(extension ? extension->name() : "Extension"_string,
                                      extension ? "Open a website, then try again."_string
                                                : "This extension has no options page."_string);
            break;
        }
        if (auto result = WebView::ExtensionActions::open_options_page(*opener->view, extension->id());
            result.is_error())
            app.show_extension_notice(extension->name(), result.error());
        break;
    }
    case ELARIS_EXTENSION_INSTALL:
        app.begin_extension_install(target);
        break;
    case ELARIS_EXTENSION_ANSWER_ACCEPT:
    case ELARIS_EXTENSION_ANSWER_DECLINE:
        if (action == ELARIS_EXTENSION_ANSWER_ACCEPT)
            app.permission_cache.clear();
        app.answer_extension_install(request, action == ELARIS_EXTENSION_ANSWER_ACCEPT);
        break;
    default:
        app.manager_prompt = nullptr;
        return fail("unknown extension action");
    }
    app.manager_prompt = nullptr;
    AK::JsonObject result;
    result.set("extensions"sv, app.installed_extensions_json());
    if (prompt.active) {
        AK::JsonObject entry;
        entry.set("kind"sv, prompt.install ? "install"sv : "notice"sv);
        entry.set("request"sv, prompt.request);
        entry.set("message"sv, prompt.message);
        result.set("prompt"sv, AK::move(entry));
    }
    *out_json = strdup(result.serialized().to_byte_string().characters());
    return *out_json ? succeed() : fail("out of memory");
}
