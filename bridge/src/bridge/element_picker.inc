// SPDX-License-Identifier: GPL-3.0-only

static HashTable<String> unique_element_ids(JsonObject const& tree) {
    HashTable<String> ids;
    HashTable<String> duplicates;
    Vector<JsonObject const*> pending;
    pending.append(&tree);
    while (!pending.is_empty()) {
        auto children = pending.take_last()->get_array("children"sv);
        if (!children.has_value())
            continue;
        for (auto const& child : children->values()) {
            if (!child.is_object() || child.as_object().get_string("type"sv).value_or({}) != "element"sv)
                continue;
            auto const& node = child.as_object();
            pending.append(&node);
            if (auto attributes = node.get_object("attributes"sv); attributes.has_value()) {
                auto id = attributes->get_string("id"sv);
                if (id.has_value() && id->bytes().size() <= 80 && ids.set(*id) != AK::HashSetResult::InsertedNewEntry)
                    duplicates.set(*id);
            }
        }
    }
    for (auto const& id : duplicates)
        ids.remove(id);
    return ids;
}

static bool picked_element_path(JsonObject const& parent, Web::UniqueNodeID target, JsonArray& path,
                                Vector<Web::UniqueNodeID>& nodes, HashTable<String> const& unique_ids, unsigned depth) {
    auto children = parent.get_array("children"sv);
    if (!children.has_value() || depth >= 64)
        return false;
    unsigned index = 0;
    for (auto const& child : children->values()) {
        if (!child.is_object())
            continue;
        auto const& node = child.as_object();
        if (node.get_string("type"sv).value_or({}) != "element"sv)
            continue;
        ++index;
        bool picked = node.get_i64("id"sv) == target.value();
        if (!picked && !picked_element_path(node, target, path, nodes, unique_ids, depth + 1))
            continue;
        JsonObject step;
        auto tag = node.get_string("name"sv);
        if (!tag.has_value() || tag->bytes().size() > 64)
            return false;
        step.set("tag"sv, *tag);
        step.set("index"sv, index);
        if (auto attributes = node.get_object("attributes"sv); attributes.has_value()) {
            if (auto id = attributes->get_string("id"sv); id.has_value() && unique_ids.contains(*id))
                step.set("id"sv, *id);
        }
        auto node_id = node.get_i64("id"sv);
        if (!node_id.has_value())
            return false;
        nodes.append(Web::UniqueNodeID(*node_id));
        path.must_append(AK::move(step));
        return true;
    }
    return false;
}

static void end_element_preview(ElarisLadybirdView* handle) {
    auto& view = *handle->view;
    if (view.has_traversable() && view.traversable().display_page()) {
        if (handle->hovering_element)
            view.stop_node_picker();
        else if (!handle->picked_nodes.is_empty() && !view.has_devtools_client())
            view.clear_highlighted_dom_node();
    }
    handle->hovering_element = false;
    handle->picked_nodes.clear();
}

static bool cancel_element_pick(ElarisLadybirdView*);

extern "C" int32_t elaris_ladybird_preview_element(ElarisLadybirdView* handle, int32_t depth, int32_t x, int32_t y) {
    if (!handle || !on_owner_thread(handle->bridge))
        return fail("element preview requires the initialization thread");
    auto& view = *handle->view;
    if (depth == -2) {
        cancel_element_pick(handle);
        end_element_preview(handle);
        return succeed();
    }
    if (view.is_private() == WebView::IsPrivate::Yes || !view.has_traversable() || !view.traversable().display_page() ||
        view.has_devtools_client() || handle->element_pick_wait)
        return succeed();
    if (depth >= 0) {
        if (static_cast<size_t>(depth) < handle->picked_nodes.size())
            view.highlight_dom_node(handle->picked_nodes[depth], {});
        return succeed();
    }
    if (!handle->hovering_element) {
        if (view.is_node_picker_active())
            return succeed();
        end_element_preview(handle);
        handle->hovering_element = true;
        using Pick = DevTools::DevToolsDelegate::NodePickerEvent;
        view.start_node_picker([handle](Pick event) {
            if (event.type == Pick::Type::Hovered && event.node_id.has_value())
                handle->view->highlight_dom_node(*event.node_id, {});
        });
    }
    view.node_picker_hover({x, y});
    return succeed();
}

static bool cancel_element_pick(ElarisLadybirdView* handle) {
    auto wait = AK::move(handle->element_pick_wait);
    if (!wait)
        return false;
    wait->stop();
    if (handle->view->has_traversable() && handle->view->traversable().display_page())
        handle->view->stop_node_picker();
    handle->view->on_received_dom_tree = nullptr;
    return true;
}

static void finish_element_pick(ElarisLadybirdView* handle, uint64_t request_id, std::string path = {}) {
    if (cancel_element_pick(handle))
        emit(handle, ELARIS_LADYBIRD_PICKED_ELEMENT, AK::move(path), 0, request_id);
}

extern "C" int32_t elaris_ladybird_pick_element(ElarisLadybirdView* handle, uint64_t request_id, int32_t x, int32_t y) {
    if (!handle || !on_owner_thread(handle->bridge))
        return fail("element picking requires a view on the initialization thread");
    end_element_preview(handle);
    auto& view = *handle->view;
    if (view.is_private() == WebView::IsPrivate::Yes || !view.has_traversable() || !view.traversable().display_page() ||
        view.has_devtools_client() || view.is_node_picker_active() || view.on_received_dom_tree) {
        emit(handle, ELARIS_LADYBIRD_PICKED_ELEMENT, {}, 0, request_id);
        return succeed();
    }
    auto const& document = view.traversable().active_document();
    auto scheme = document.creation_url().scheme();
    if (scheme != "https"sv && scheme != "http"sv) {
        emit(handle, ELARIS_LADYBIRD_PICKED_ELEMENT, {}, 0, request_id);
        return succeed();
    }
    handle->element_pick_wait = Core::Timer::create_single_shot(AK::Duration::from_seconds(5),
                                                                [weak = view.make_weak_ptr(), handle, request_id] {
                                                                    if (weak)
                                                                        finish_element_pick(handle, request_id);
                                                                });
    handle->element_pick_wait->start();
    using Pick = DevTools::DevToolsDelegate::NodePickerEvent;
    view.start_node_picker([handle, request_id, document_id = document.id()](Pick pick) {
        auto& view = *handle->view;
        if (pick.type != Pick::Type::Picked || !pick.node_id.has_value() ||
            view.traversable().active_document().id() != document_id) {
            finish_element_pick(handle, request_id);
            return;
        }
        view.on_received_dom_tree = [handle, request_id, document_id, target = *pick.node_id](JsonObject tree) {
            JsonArray path;
            if (handle->view->traversable().active_document().id() != document_id ||
                !picked_element_path(tree, target, path, handle->picked_nodes, unique_element_ids(tree), 0)) {
                finish_element_pick(handle, request_id);
                return;
            }
            auto json = path.serialized().to_byte_string();
            finish_element_pick(handle, request_id, {json.characters(), json.length()});
        };
        view.inspect_dom_tree();
    });
    view.node_picker_pick({x, y});
    return succeed();
}
