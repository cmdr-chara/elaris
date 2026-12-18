#pragma once

#include <elaris_ladybird.h>

#include "../src/session_directory.h"

extern "C" int32_t elaris_ladybird_test_create_private_view(ElarisLadybird*, uint64_t, ElarisLadybirdView**);
extern "C" int32_t elaris_ladybird_test_reset_private_session(ElarisLadybird*);
extern "C" int32_t elaris_ladybird_test_start_private_download(ElarisLadybirdView*, char const* url,
                                                               char const* filename);
extern "C" uint64_t elaris_ladybird_test_private_request_servers(ElarisLadybird*);

extern "C" int32_t elaris_ladybird_test_open_session(ElarisLadybird*, uint64_t key, uint64_t* id);
/* Negative control: removes the guard that stops network children after a root is replaced. */
extern "C" int32_t elaris_ladybird_test_drop_storage_guard(ElarisLadybird*, uint64_t id);
extern "C" int32_t elaris_ladybird_test_clear_session(ElarisLadybird*, uint64_t id, ClearCategory);
extern "C" int32_t elaris_ladybird_test_view_content_blocking(ElarisLadybirdView*, int32_t* enabled, uint64_t* sites);
extern "C" int32_t elaris_ladybird_test_session_data_root(ElarisLadybird*, uint64_t id, char* out, size_t capacity);
extern "C" int32_t elaris_ladybird_test_crash_in_session_write(ElarisLadybird*, uint64_t id, int exit_code);
extern "C" int32_t elaris_ladybird_test_session_database_intact(ElarisLadybird*, uint64_t id);
extern "C" int32_t elaris_ladybird_test_view_permission(ElarisLadybirdView*, char const* site, char const* key,
                                                        int32_t* blocked, int32_t* decision);
extern "C" int32_t elaris_ladybird_test_view_force_dark(ElarisLadybirdView*, int32_t* enabled, uint64_t* overrides);
extern "C" uint64_t elaris_ladybird_test_session_child(ElarisLadybirdView*, bool network, bool terminate);

// 0 expects cleared stores, 1 and 2 identify the distinct fixture values.
extern "C" bool elaris_ladybird_test_session_stores(ElarisLadybirdView*, unsigned value, bool seed);

extern "C" int32_t elaris_ladybird_test_pause_transfer(ElarisLadybirdView* handle, bool pause, uint64_t* id);
