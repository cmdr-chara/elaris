static void clear_authentication(ElarisLadybirdView& handle) {
    auto token = std::exchange(handle.authentication_token, 0);
    handle.authentication_id = 0;
    emit(&handle, ELARIS_LADYBIRD_AUTHENTICATION, {}, 0, token);
}

static void finish_authentication(ElarisLadybirdView& handle,
                                  Optional<WebView::AuthenticationStore::Credentials> credentials = {}) {
    auto id = handle.authentication_id;
    if (!id)
        return;
    clear_authentication(handle);
    handle.view->authentication_closed(id, AK::move(credentials));
}

static void cancel_authentication(ElarisLadybirdView& handle) {
    while (handle.authentication_id)
        finish_authentication(handle);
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
    if (handle.bridge->callback &&
        (kind == ELARIS_LADYBIRD_DIALOG_BEFORE_UNLOAD || (!handle.authentication_id && !handle.page_covered)))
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
        case FormPicker::Datalist:
            handle.view->select_dropdown_closed(select_request_id, {});
            break;
        }
    }
    emit(&handle, picker_event(picker));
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
    event.kind = picker_event(picker);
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
        // Extensions without their dot, MIME types, and ranges such as image/*.
        AK::JsonArray accept;
        for (auto const& item : filter.filters) {
            item.visit(
                [&](Web::HTML::FileFilter::FileType type) {
                    switch (type) {
                    case Web::HTML::FileFilter::FileType::Audio:
                        accept.must_append("audio/*"sv);
                        break;
                    case Web::HTML::FileFilter::FileType::Image:
                        accept.must_append("image/*"sv);
                        break;
                    case Web::HTML::FileFilter::FileType::Video:
                        accept.must_append("video/*"sv);
                        break;
                    }
                },
                [&](auto const& type_or_extension) { accept.must_append(type_or_extension.value.to_utf8()); });
        }
        AK::JsonObject payload;
        payload.set("kind"sv, "file"sv);
        handle.picker_allows_multiple = multiple == Web::HTML::AllowMultipleFiles::Yes;
        payload.set("multiple"sv, handle.picker_allows_multiple);
        payload.set("accept"sv, AK::move(accept));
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
        if (handle.picker == FormPicker::Select || handle.picker == FormPicker::Datalist)
            cancel_form_picker(handle, false);
    };
    handle.view->on_request_select_dropdown = [&handle](u64 request_id, Gfx::IntRect rect, float,
                                                        Vector<Web::HTML::SelectItem> items) {
        auto datalist = !items.is_empty() && items.first().has<Web::HTML::DataListSuggestion>();
        // An updated menu supersedes the earlier UI but must not dismiss the new request.
        if (datalist && handle.picker == FormPicker::Datalist && handle.select_request_id == request_id)
            handle.picker_options.clear();
        else
            cancel_form_picker(handle, handle.picker != FormPicker::Select && handle.picker != FormPicker::Datalist);
        handle.select_request_id = request_id;
        if (datalist && rect.is_empty()) {
            handle.picker = FormPicker::Datalist;
            cancel_form_picker(handle, true);
            return;
        }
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
            if (item.has<Web::HTML::DataListSuggestion>() != datalist)
                continue;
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
                       },
                       [&](Web::HTML::DataListSuggestion const& suggestion) {
                           AK::JsonObject row;
                           row.set("id"sv, suggestion.id);
                           row.set("value"sv, suggestion.value.to_utf8());
                           row.set("label"sv, suggestion.label.to_utf8());
                           row.set("highlighted"sv, suggestion.highlighted);
                           handle.picker_options.push_back(suggestion.id);
                           rows.must_append(AK::move(row));
                       });
        }
        AK::JsonObject payload;
        payload.set("kind"sv, datalist ? "datalist"sv : "select"sv);
        payload.set("x"sv, rect.x());
        payload.set("y"sv, datalist ? rect.y() : rect.bottom());
        payload.set("minimum_width"sv, rect.width());
        if (datalist)
            payload.set("height"sv, rect.height());
        payload.set("rows"sv, AK::move(rows));
        show_form_picker(handle, datalist ? FormPicker::Datalist : FormPicker::Select, payload);
    };
}
