#ifndef ELARIS_LADYBIRD_H
#define ELARIS_LADYBIRD_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct ElarisLadybird ElarisLadybird;
typedef struct ElarisLadybirdView ElarisLadybirdView;
typedef struct ElarisLadybirdWaker ElarisLadybirdWaker;

typedef enum {
    ELARIS_LADYBIRD_NAVIGATION = 1,
    ELARIS_LADYBIRD_TITLE = 2,
    ELARIS_LADYBIRD_LOADING = 3,
    ELARIS_LADYBIRD_FRAME = 4,
    ELARIS_LADYBIRD_HISTORY = 5, /* Whether the view can go back or forward changed. */
    ELARIS_LADYBIRD_FAVICON = 6,
    ELARIS_LADYBIRD_NEW_TAB,
    ELARIS_LADYBIRD_CONTEXT_MENU,
    ELARIS_LADYBIRD_CLIPBOARD, /* value: 1 for potentially sensitive text from an extension. */
    ELARIS_LADYBIRD_IME_CARET,
    ELARIS_LADYBIRD_NAVIGATION_COMMITTED = 11,
    /* A single-word search resolved to the local HTTP URL in text; request_id echoes the lookup. */
    ELARIS_LADYBIRD_SEARCH_HOST = 250,
    ELARIS_LADYBIRD_PICKED_ELEMENT = 251,
    ELARIS_LADYBIRD_DOWNLOAD = 12,
    ELARIS_LADYBIRD_FIND_RESULT = 13,
    ELARIS_LADYBIRD_SELECTED_TEXT = 14,
    ELARIS_LADYBIRD_PEEK = 15,
    ELARIS_LADYBIRD_LOAD_ERROR = 16,
    ELARIS_LADYBIRD_HOVERED_LINK = 17,
    ELARIS_LADYBIRD_TOOLTIP = 18,
    ELARIS_LADYBIRD_CURSOR = 19,
    ELARIS_LADYBIRD_PAGE_DIALOG = 20,
    ELARIS_LADYBIRD_CLOSE_DECISION = 21,
    ELARIS_LADYBIRD_FORM_PICKER = 22,      /* JSON in text, empty when dismissed. */
    ELARIS_LADYBIRD_NAVIGATION_ITEMS = 23, /* JSON session history targets in text; request_id echoes the request. */
    ELARIS_LADYBIRD_PERMISSION_PROMPT = 24,
    ELARIS_LADYBIRD_PERMISSION_SAVED = 25,
    ELARIS_LADYBIRD_PERMISSION_USE = 26, /* Permission key in text, visible flag in value. */
    /* Element fullscreen in value, sent before the page lays out for it. FULLSCREEN_LAID_OUT follows on Linux. */
    ELARIS_LADYBIRD_WEB_FULLSCREEN = 27,
    ELARIS_LADYBIRD_POPUP = 28, /* request_id holds the popup. 0 background, 1 active, 2 extension, 3 mini window. */
    ELARIS_LADYBIRD_POPUP_CLOSED = 29,
    /* URL in text, initiator origin in destination, application in selection. Value 1 asks to open the
     * link, 2 reports that it cannot be opened, and 0 clears the notice. */
    ELARIS_LADYBIRD_EXTERNAL_URL = 30,
    /* Browser-level, so view_id is 0. request_id echoes clear_browsing_data; value 0 reports a failure. */
    ELARIS_LADYBIRD_BROWSING_DATA_CLEARED = 31,
    /* JSON in text while accessibility is on. Value 1 is a whole tree {"seq","nodes"}, 2 a change
     * {"base","seq","nodes","removed"}, and 3 a focus change {"focus"}. */
    ELARIS_LADYBIRD_ACCESSIBILITY = 32,
    /* A wheel event finished. Value 1 when the page cancelled it with preventDefault, 2 when its scrolling moved
     * a scroller along the x axis, otherwise 0. Other scrolls, and elastic overscroll, do not count, so the host
     * may still use a sideways wheel that scrolls nothing sideways for a history swipe. */
    ELARIS_LADYBIRD_WHEEL_RESULT = 33,
    /* Whether the page is playing audio, in value. */
    ELARIS_LADYBIRD_PLAYING_AUDIO = 34,
    /* The page's process ended: value 1 when it crashed, 2 when it was ended for its memory use, and 0 once a reload
     * recovers the tab. The failed URL is in text. */
    ELARIS_LADYBIRD_CRASHED = 35,
    /* A screenshot was saved, its path in text, with value 1; or it failed, the reason in text, with value 0. */
    ELARIS_LADYBIRD_SCREENSHOT = 36,
    /* What the page can be translated into, as JSON in text: {"offered","translated","items":[{"language","label",
     * "checked","download","enabled"}]}. */
    ELARIS_LADYBIRD_TRANSLATION = 37,
    /* Answers elaris_ladybird_discard: value 1 once the tab's state is kept and its view may close, 0 when the tab
     * stays loaded, with Ladybird's DiscardBlockers bits saying why in request_id. */
    ELARIS_LADYBIRD_DISCARD = 38,
    /* The Compositor shows the view's frames in a CoreAnimation context of its own, whose ID is request_id
     * (0 when it no longer does). The host shows it with a CALayerHost. macOS only. */
    ELARIS_LADYBIRD_REMOTE_LAYER = 39,
    /* A frame snapshot the host asked for (elaris_ladybird_request_snapshot), in the favicon pixel fields;
     * they are empty when the view had no frame. request_id echoes the requested revision. */
    ELARIS_LADYBIRD_SNAPSHOT = 40,
    /* The tab holding this page's source (elaris_ladybird_view_source), pending in request_id. The host adopts it
     * with elaris_ladybird_adopt_popup. */
    ELARIS_LADYBIRD_SOURCE_TAB = 41,
    /* The image a context menu was opened on, for elaris_ladybird_copy_context_image, in the favicon pixel
     * fields. */
    ELARIS_LADYBIRD_CONTEXT_IMAGE = 42,
    /* The step of a passkey ceremony the page's user must see, as JSON in text, with value 1 and the step's id in
     * request_id. A step with the same id is an update, and value 0 takes the step away. The JSON is described in
     * src/passkey/passkey_prompter.h. */
    ELARIS_LADYBIRD_PASSKEY = 43,
    /* The page asked to lock the pointer (value 1), or its lock ended (value 0). Answer a request with
     * elaris_ladybird_answer_pointer_lock. */
    ELARIS_LADYBIRD_POINTER_LOCK = 44,
    /* A reset (request_id 0), then one name and RGBA icon per extension load serial, with the extension's ID in
     * selection. */
    ELARIS_LADYBIRD_EXTENSION = 45,
    /* Prompt kind in value, plain text in text, reply token in request_id. */
    ELARIS_LADYBIRD_EXTENSION_PROMPT = 46,
    /* Preferred popup size in CSS pixels. Width in value, height in request_id. */
    ELARIS_LADYBIRD_EXTENSION_SIZE = 47,
    ELARIS_LADYBIRD_ACTIVATE = 48,
    /* The page has laid out for the last WEB_FULLSCREEN, or took too long to. Linux only. */
    ELARIS_LADYBIRD_FULLSCREEN_LAID_OUT = 49,
    /* Same dimensions as EXTENSION_SIZE, for layout before the popup can be shown. */
    ELARIS_LADYBIRD_EXTENSION_MEASURE = 50,
    ELARIS_LADYBIRD_PLAYBACK = 51,
    ELARIS_LADYBIRD_ARTWORK = 52,
    ELARIS_LADYBIRD_VALIDATION_MESSAGE = 53,
    ELARIS_LADYBIRD_SCREEN_WAKE_LOCK = 54,
    /* Challenge origin in text, reply token in request_id. Value 1 for this site, 2 for another, 0 to close. */
    ELARIS_LADYBIRD_AUTHENTICATION = 200,
    /* Hide the previous page while authenticating a top-level navigation. */
    ELARIS_LADYBIRD_PAGE_COVER = 201,
    ELARIS_LADYBIRD_DATALIST = 210,
    /* An extension side panel was opened. `view_id` is the active tab, `request_id` names the
     * pending side-panel view and text is the extension name. Adopt it before using the view. */
    ELARIS_LADYBIRD_EXTENSION_SIDEBAR_OPEN = 220,
    /* The side panel was shown or hidden while its tab-specific state persisted. */
    ELARIS_LADYBIRD_EXTENSION_SIDEBAR_VISIBILITY = 221,
    /* The side panel's native view was closed by Ladybird or the extension page. */
    ELARIS_LADYBIRD_EXTENSION_SIDEBAR_CLOSED = 222,
    ELARIS_LADYBIRD_MINI_LINK = 223,
    ELARIS_LADYBIRD_EXTENSION_BINDINGS = 230,
    ELARIS_LADYBIRD_EXTENSION_WINDOW_REQUEST = 231,
} ElarisLadybirdEventKind;

typedef enum {
    ELARIS_EXTENSION_CLICK = 1,
    ELARIS_EXTENSION_REMOVE = 2,
    ELARIS_EXTENSION_ACCEPT = 4,
    ELARIS_EXTENSION_DISMISS = 5,
} ElarisExtensionAction;

typedef enum {
    ELARIS_EXTENSION_CLOSED = 0,
    ELARIS_EXTENSION_PERMISSION = 3,
    ELARIS_EXTENSION_NOTICE = 4,
} ElarisExtensionPrompt;

/* A click or removal names a load serial. A prompt reply names the prompt token. */
int32_t elaris_ladybird_extension(ElarisLadybirdView*, int32_t action, uint64_t token);
int32_t elaris_ladybird_extension_command(ElarisLadybirdView*, const char* shortcut);

typedef enum {
    ELARIS_EXTENSION_LIST = 0,
    ELARIS_EXTENSION_ENABLE = 1,
    ELARIS_EXTENSION_DISABLE = 2,
    ELARIS_EXTENSION_UNINSTALL = 3,
    ELARIS_EXTENSION_OPTIONS = 4,
    ELARIS_EXTENSION_INSTALL = 5,
    ELARIS_EXTENSION_ANSWER_ACCEPT = 6,
    ELARIS_EXTENSION_ANSWER_DECLINE = 7,
    ELARIS_EXTENSION_REVIEW = 8,
    ELARIS_EXTENSION_ALLOW_PRIVATE = 240,
    ELARIS_EXTENSION_DENY_PRIVATE = 241,
} ElarisExtensionManagement;

/* The extensions page's one door to the installed extensions. It does the action, then writes the installed list to
 * *out_json as {"extensions": [{"id", "name", "version", "enabled", "loaded", "can_review", "load_error",
 * "update_pending", "removal_pending", "private_browsing_allowed", "private_browsing_refused",
 * "has_options", "permissions": [{"heading", "lines"}]}], "prompt": {"kind", "request", "message"}}. "permissions" is
 * missing for an extension whose package can't be read. "prompt" is there when the action needs the user: kind
 * "install" is an install to answer with ANSWER_ACCEPT or ANSWER_DECLINE and the request; kind "notice" is what went
 * wrong, or what takes effect later. `argument` is the extension ID, or the package path for INSTALL; `request`
 * names the install for an answer. REVIEW requests an install prompt for an eligible installed ID.
 * An install that is not answered here is declined, so only this call can install.
 * OPTIONS needs a website open in the default session to open the tab from. Free the string with
 * elaris_ladybird_free_string(). */
int32_t elaris_ladybird_manage_extensions(ElarisLadybird*, int32_t action, char const* argument, uint64_t request,
                                          char** out_json);

/* Permission event text is the origin and selection is the permission key.
 * Prompt value 1 is a question, 2 is an OS denial notice, and 0 clears the prompt.
 * Saved value 1 is Allow and 2 is Block. Reply choice 0 dismisses, 1 allows, 2 blocks and 3 allows while the
 * site is in use, which saves nothing. */
int32_t elaris_ladybird_reply_to_permission(ElarisLadybirdView*, uint64_t request_id, int32_t choice);
/* Replace the ordinary session's site decisions with rows of [origin, key, choice]. */
int32_t elaris_ladybird_set_permissions(ElarisLadybird*, char const* json);
int32_t elaris_ladybird_set_permission_default(ElarisLadybird*, char const* key, int32_t blocked);
/* Bind a popup opened by source to a host view id. */
int32_t elaris_ladybird_adopt_popup(ElarisLadybird*, uint64_t source, uint64_t request_id, uint64_t view_id,
                                    ElarisLadybirdView**);
/* Binds a pending extension side panel to the host tab id and surface. */
int32_t elaris_ladybird_adopt_extension_sidebar(ElarisLadybird*, uint64_t source, uint64_t request_id, uint64_t view_id,
                                                ElarisLadybirdView**);
int32_t elaris_ladybird_exit_web_fullscreen(ElarisLadybirdView*);
/* Starts or stops reporting the page's accessibility tree as ACCESSIBILITY events. Starting asks for
 * the whole tree again, which also recovers from a change that did not apply. */
int32_t elaris_ladybird_set_accessibility(ElarisLadybirdView*, int32_t enabled);
/* Asks the page to "press", "focus" or "scroll_into_view" an accessibility node. */
int32_t elaris_ladybird_accessibility_action(ElarisLadybirdView*, int64_t node_id, char const* action);
// Sets a range input's value. Ladybird honours it for `<input type=range>` only and ignores other nodes.
int32_t elaris_ladybird_accessibility_set_value(ElarisLadybirdView*, int64_t node_id, double value);
/* Sets a text control's entire value or replaces just the current selection. */
int32_t elaris_ladybird_accessibility_set_text(ElarisLadybirdView*, int64_t node_id, char const* text,
                                               int32_t replace_selection);
/* Sets the caret or selection in a text node, in Unicode character offsets. */
int32_t elaris_ladybird_accessibility_select(ElarisLadybirdView*, int64_t node_id, int32_t start, int32_t end);
/* Answers the view's current EXTERNAL_URL event; stale request ids are ignored. */
int32_t elaris_ladybird_reply_to_external_url(ElarisLadybirdView*, uint64_t request_id, int32_t open);
/* Answers a PASSKEY step: choice is the index of the option the user chose, or -1 when the user cancelled or closed
 * the step. Stale request ids are ignored. */
int32_t elaris_ladybird_reply_to_passkey(ElarisLadybirdView*, uint64_t request_id, int32_t choice);
/* Answers a PASSKEY step that asks for a PIN, in UTF-8; null when the user gave none. */
int32_t elaris_ladybird_reply_to_passkey_pin(ElarisLadybirdView*, uint64_t request_id, char const* pin);
/* Choice 0 resets a permission, 1 allows it, and 2 blocks it. */
int32_t elaris_ladybird_set_permission(ElarisLadybird*, char const* origin, char const* key, int32_t choice);
/* Private view only. Choice -1 reads; 0 resets, 1 allows, 2 blocks. A stale origin returns -1 in result. */
int32_t elaris_ladybird_private_site_permission(ElarisLadybirdView*, char const* origin, char const* key,
                                                int32_t choice, int32_t* result);

typedef enum {
    ELARIS_LADYBIRD_DIALOG_CLOSED = 0,
    ELARIS_LADYBIRD_DIALOG_ALERT = 1,
    ELARIS_LADYBIRD_DIALOG_CONFIRM,
    ELARIS_LADYBIRD_DIALOG_PROMPT,
    ELARIS_LADYBIRD_DIALOG_BEFORE_UNLOAD,
} ElarisLadybirdDialogKind;

typedef enum {
    ELARIS_LADYBIRD_DOWNLOAD_IN_PROGRESS = 1,
    ELARIS_LADYBIRD_DOWNLOAD_PAUSED,
    ELARIS_LADYBIRD_DOWNLOAD_COMPLETED,
    ELARIS_LADYBIRD_DOWNLOAD_CANCELLED,
    ELARIS_LADYBIRD_DOWNLOAD_FAILED,
} ElarisLadybirdDownloadStatus;

/* Bit flags for HISTORY events' value. */
#define ELARIS_LADYBIRD_HISTORY_BACK 1
#define ELARIS_LADYBIRD_HISTORY_FORWARD 2

typedef struct {
    ElarisLadybirdEventKind kind;
    uint64_t view_id;            /* The id the host gave the view that raised the event. */
    const char* text;            /* Borrowed until the callback returns; empty when unused. */
    int32_t value;               /* LOADING state, HISTORY flags, or SNAPSHOT original edge colour as 0x01RRGGBB. */
    const uint8_t* favicon_rgba; /* Borrowed RGBA8 pixels for FAVICON and SNAPSHOT, null when there are none. */
    int32_t favicon_width;
    int32_t favicon_height;
    int32_t favicon_stride;
    uint64_t request_id;
    const char* selection;
    int32_t caret[4]; /* Device pixels, relative to the viewport. */
    uint64_t download_id;
    uint64_t bytes_downloaded;
    uint64_t total_bytes;
    int32_t has_total_bytes;
    ElarisLadybirdDownloadStatus download_status;
    const char* destination; /* Borrowed UTF-8 path, valid until the callback returns. */
    const char* error;       /* Borrowed UTF-8 error, valid until the callback returns. */
    uint64_t current_match_index;
    uint64_t total_match_count;
    int32_t has_total_match_count;
    int32_t width;
    int32_t height;
    /* CONTEXT_MENU: what extensions add to the menu, as JSON [{"id","name","items":[{"id","parent","type","title",
     * "enabled","checked"}]}], each item after its parent. Null when there is none. */
    const char* extension_menus;
    const struct ElarisLadybirdClipboard* clipboard;
} ElarisLadybirdEvent;

typedef void (*ElarisLadybirdEventCallback)(void* context, const ElarisLadybirdEvent* event);

/* Returned by elaris_ladybird_frame() while the view has not presented a frame yet. */
#define ELARIS_LADYBIRD_NO_FRAME 1
/* Returned by elaris_ladybird_gpu_frame() while every GPU surface is still in the host's hands. Ask again after
 * elaris_ladybird_release_frames(). */
#define ELARIS_LADYBIRD_BUSY 2
/* The displayed frame is a CPU bitmap, not a DMA-BUF. */
#define ELARIS_LADYBIRD_BITMAP_FRAME 3

typedef enum {
    /* Four bytes per pixel in R, G, B, A order; alpha is always opaque (255). */
    ELARIS_LADYBIRD_PIXEL_FORMAT_RGBA8 = 1,
} ElarisLadybirdPixelFormat;

/* The frame on display, described in device pixels. */
typedef struct {
    int32_t width;
    int32_t height;
    int32_t stride; /* Bytes per row elaris_ladybird_copy_frame() writes: width * 4. */
    ElarisLadybirdPixelFormat format;
    double device_pixel_ratio;
    /* What changed since the last copy (the whole frame after a size change). Empty when nothing did. */
    int32_t damage_x;
    int32_t damage_y;
    int32_t damage_width;
    int32_t damage_height;
    uint64_t serial; /* Increases with every frame the view presents. */
} ElarisLadybirdFrame;

/* The frame on display, shared with the host's GPU instead of copied.
 *
 * macOS: io_surface is a borrowed IOSurfaceRef of exactly width x height pixels, the bridge's own copy of the frame,
 * which stays unchanged until elaris_ladybird_release_frames() reports a newer frame drawn.
 *
 * Linux: dmabuf_fd is a descriptor the host owns for the frame's single-plane dmabuf (DRM format dmabuf_format, at
 * dmabuf_offset with rows of dmabuf_stride bytes, laid out by dmabuf_modifier). The dmabuf is dmabuf_width x
 * dmabuf_height pixels, the size its layout was made for, and the frame is its top-left width x height corner.
 * bitmap_id names the backing store, whose dmabuf the same descriptor refers to every time it shows a frame.
 * Ladybird does not paint into the store again until elaris_ladybird_release_frames() reports this frame, or a newer
 * one, read. */
typedef struct {
    void* io_surface;
    int32_t dmabuf_fd;
    uint32_t dmabuf_offset;
    uint32_t dmabuf_stride;
    uint32_t dmabuf_format;
    uint64_t dmabuf_modifier;
    int32_t dmabuf_width;
    int32_t dmabuf_height;
    int32_t bitmap_id;
    int32_t width;
    int32_t height;
    double device_pixel_ratio;
    uint64_t serial; /* As in ElarisLadybirdFrame. */
} ElarisLadybirdGpuFrame;

typedef enum {
    ELARIS_LADYBIRD_MOUSE_DOWN = 1,
    ELARIS_LADYBIRD_MOUSE_UP = 2,
    ELARIS_LADYBIRD_MOUSE_MOVE = 3,
    ELARIS_LADYBIRD_MOUSE_LEAVE = 4,
    ELARIS_LADYBIRD_MOUSE_WHEEL = 5,
    ELARIS_LADYBIRD_MOUSE_CANCEL = 6,
} ElarisLadybirdMouseType;

/* Bit flags for buttons. */
#define ELARIS_LADYBIRD_BUTTON_PRIMARY 1
#define ELARIS_LADYBIRD_BUTTON_SECONDARY 2
#define ELARIS_LADYBIRD_BUTTON_MIDDLE 4
/* A mouse's back and forward buttons. Releasing one traverses the view's history unless the page
 * cancels the mouseup, as in Ladybird's own views. */
#define ELARIS_LADYBIRD_BUTTON_BACKWARD 8
#define ELARIS_LADYBIRD_BUTTON_FORWARD 16

/* Bit flags for modifiers. SUPER is Command on macOS. */
#define ELARIS_LADYBIRD_MOD_ALT 1
#define ELARIS_LADYBIRD_MOD_CTRL 2
#define ELARIS_LADYBIRD_MOD_SHIFT 4
#define ELARIS_LADYBIRD_MOD_SUPER 8

/* Where a touchpad scroll is in its gesture. Plain wheel notches have no gesture. */
typedef enum {
    ELARIS_LADYBIRD_WHEEL_PHASE_NONE = 0,
    ELARIS_LADYBIRD_WHEEL_PHASE_ONGOING = 1,  /* Fingers on the touchpad. */
    ELARIS_LADYBIRD_WHEEL_PHASE_MOMENTUM = 2, /* Coasting after the fingers lifted. */
    ELARIS_LADYBIRD_WHEEL_PHASE_ENDED = 3,    /* The fingers lifted, or the momentum stopped. */
} ElarisLadybirdWheelPhase;

typedef struct {
    ElarisLadybirdMouseType type;
    int32_t x; /* Device pixels from the view's top-left. */
    int32_t y;
    int32_t button;  /* The button that changed, for DOWN and UP. */
    int32_t buttons; /* Every button held after the event. */
    int32_t modifiers;
    /* WHEEL only: logical pixels to scroll the page by; positive scrolls toward its end (down, right). */
    double wheel_delta_x;
    double wheel_delta_y;
    int32_t wheel_precise; /* Nonzero for touchpad-like pixel deltas rather than wheel notches. */
    ElarisLadybirdWheelPhase wheel_phase;
    int32_t click_count;
    /* Nonzero while the pointer is locked: how far it moved, in device pixels. Events of a locked pointer carry it. */
    int32_t locked;
    double locked_movement_x;
    double locked_movement_y;
} ElarisLadybirdMouseEvent;

/* A trackpad pinch, which zooms the page's visual viewport about the pointer as Ladybird's own UI does. */
typedef struct {
    int32_t x; /* Device pixels from the view's top-left. */
    int32_t y;
    int32_t modifiers;
    double scale_delta;        /* Scale by 1 + scale_delta; positive zooms in. */
    int32_t continues_gesture; /* Nonzero for every step of a pinch after its first. */
} ElarisLadybirdPinchEvent;

typedef enum {
    ELARIS_LADYBIRD_KEY_PRESS = 1,
    ELARIS_LADYBIRD_KEY_RELEASE = 2,
} ElarisLadybirdKeyType;

typedef enum {
    ELARIS_LADYBIRD_KEY_CHARACTER = 1, /* The key that types code_point. */
    ELARIS_LADYBIRD_KEY_RETURN,
    ELARIS_LADYBIRD_KEY_BACKSPACE,
    ELARIS_LADYBIRD_KEY_DELETE,
    ELARIS_LADYBIRD_KEY_TAB,
    ELARIS_LADYBIRD_KEY_ESCAPE,
    ELARIS_LADYBIRD_KEY_LEFT,
    ELARIS_LADYBIRD_KEY_RIGHT,
    ELARIS_LADYBIRD_KEY_UP,
    ELARIS_LADYBIRD_KEY_DOWN,
    ELARIS_LADYBIRD_KEY_HOME,
    ELARIS_LADYBIRD_KEY_END,
    ELARIS_LADYBIRD_KEY_PAGE_UP,
    ELARIS_LADYBIRD_KEY_PAGE_DOWN,
    ELARIS_LADYBIRD_KEY_INSERT,
    ELARIS_LADYBIRD_KEY_PRINTSCREEN,
    ELARIS_LADYBIRD_KEY_SCROLLLOCK,
    ELARIS_LADYBIRD_KEY_PAUSE,
    ELARIS_LADYBIRD_KEY_SHIFTLEFT,
    ELARIS_LADYBIRD_KEY_SHIFTRIGHT,
    ELARIS_LADYBIRD_KEY_CONTROLLEFT,
    ELARIS_LADYBIRD_KEY_CONTROLRIGHT,
    ELARIS_LADYBIRD_KEY_ALTLEFT,
    ELARIS_LADYBIRD_KEY_ALTRIGHT,
    ELARIS_LADYBIRD_KEY_SUPERLEFT,
    ELARIS_LADYBIRD_KEY_SUPERRIGHT,
    ELARIS_LADYBIRD_KEY_CAPSLOCK,
    ELARIS_LADYBIRD_KEY_NUMLOCK,
    ELARIS_LADYBIRD_KEY_MENU,
    ELARIS_LADYBIRD_KEY_F1 = 32,
    ELARIS_LADYBIRD_KEY_F12 = 43,
    ELARIS_LADYBIRD_KEY_F13 = 44,
    ELARIS_LADYBIRD_KEY_F19 = 50,
} ElarisLadybirdKey;

typedef struct {
    ElarisLadybirdKeyType type;
    ElarisLadybirdKey key;
    int32_t modifiers;
    uint32_t code_point; /* CHARACTER only. */
    int32_t repeat;
} ElarisLadybirdKeyEvent;

/* Development and test switches as bit flags. The Rust host sets them only in debug builds, and tests set them from
 * their own environment; release builds never set them, so the bridge reads no environment variables of its own. */
#define ELARIS_LADYBIRD_DEV_SANDBOX_OFF 1u
#define ELARIS_LADYBIRD_DEV_TEST_LOCATION 2u
#define ELARIS_LADYBIRD_DEV_MICROPHONE_DENIED 4u
#define ELARIS_LADYBIRD_DEV_GPU_FRAMES 8u
/* Call before elaris_ladybird_create. */
void elaris_ladybird_set_dev_options(uint32_t options);
void elaris_ladybird_set_browser_shortcuts(const char* shortcuts);
void elaris_ladybird_watch_extension_bindings(ElarisLadybird* bridge);
void elaris_ladybird_watch_extension_windows(ElarisLadybird*);
int32_t elaris_ladybird_report_window(ElarisLadybird*, uint64_t key, uint64_t const* tabs, size_t count, size_t pinned,
                                      int32_t current, int32_t const bounds[4], uint8_t state, uint8_t popup,
                                      uint8_t focused, uint8_t closing, uint8_t is_private, uint64_t moved);
void elaris_ladybird_window_request_done(ElarisLadybird*, uint64_t request, char const* error, uint64_t new_window);
/* Whether the host shows frames from GPU memory (Linux: as dmabufs it reads in place, or hands to the window system),
 * as ELARIS_LADYBIRD_DEV_GPU_FRAMES also asks. Call before elaris_ladybird_create. */
void elaris_ladybird_request_gpu_frames(int32_t requested);
/* The DRM device (dev_t) the window system presents on, for the Compositor to paint on that GPU too. Linux only; 0 is
 * unknown. Call before elaris_ladybird_gpu_frames_supported and elaris_ladybird_create. */
void elaris_ladybird_set_presentation_device(uint64_t device, const uint64_t* modifiers, size_t count);
/* All calls, including callbacks, run on the thread that initializes the bridge. resource_dir may be NULL to use
 * the resources Ladybird finds beside its helper processes. */
int32_t elaris_ladybird_create(const char* resource_dir, const char* profile_dir, ElarisLadybirdEventCallback callback,
                               void* context, ElarisLadybird** out_bridge);
int32_t elaris_ladybird_create_with_session(const char* resource_dir, const char* profile_dir,
                                            int32_t restore_session_cookies, ElarisLadybirdEventCallback callback,
                                            void* context, ElarisLadybird** out_bridge);
/* An optional per-application destination override. NULL restores the operating system Downloads directory. */
int32_t elaris_ladybird_set_download_directory(ElarisLadybird* bridge, const char* path);
/* Starts an HTTP(S) URL through Ladybird's request server and returns its Ladybird-side ID. */
int32_t elaris_ladybird_start_download(ElarisLadybird* bridge, const char* url, const char* suggested_filename,
                                       uint64_t* out_download_id);
/* Starts an HTTP(S) URL to a destination the user chose, replacing any file already there. */
int32_t elaris_ladybird_start_download_to(ElarisLadybird* bridge, const char* url, const char* destination,
                                          uint64_t* out_download_id);
int32_t elaris_ladybird_cancel_download(ElarisLadybird* bridge, uint64_t download_id);
/* Cancels every in-flight download. */
int32_t elaris_ladybird_cancel_active_downloads(ElarisLadybird* bridge);
/* Pauses (pause 1) or resumes (pause 0) a download. DOWNLOAD events' value carries bit 1 for a private
 * window's download, bit 2 when it can resume, bit 4 while it waits to retry, and bit 8 on its first report. */
int32_t elaris_ladybird_pause_download(ElarisLadybird* bridge, uint64_t download_id, int32_t pause);
/* Before shutdown: pauses resumable downloads, which Ladybird restores next launch, and cancels the rest. */
int32_t elaris_ladybird_suspend_downloads(ElarisLadybird* bridge);
/* Creates a view; every event it raises carries view_id, which the host chooses. */
int32_t elaris_ladybird_create_view(ElarisLadybird* bridge, uint64_t view_id, ElarisLadybirdView** out_view);
/* Creates a view in the shared private session, without extensions. */
int32_t elaris_ladybird_create_private_view(ElarisLadybird*, uint64_t view_id, ElarisLadybirdView** out_view);
/* Only for the default profile. Extensions require individual private browsing permission. */
int32_t elaris_ladybird_create_default_private_view(ElarisLadybird*, uint64_t view_id, ElarisLadybirdView** out_view);
/* Opens a native session in the data and cache roots a profile owns, both absolute. The roots must belong to this user
 * and not be in use; a busy or replaced one is refused. Returns the session's number in id. */
int32_t elaris_ladybird_open_session_at(ElarisLadybird*, char const* data, char const* cache, uint64_t* id);
int32_t elaris_ladybird_open_session_with_cookies(ElarisLadybird*, char const* data, char const* cache,
                                                  int32_t restore_session_cookies, uint64_t* id);
/* Creates a view in a native session, with the host's view_id on every event it raises. */
int32_t elaris_ladybird_session_view(ElarisLadybird*, uint64_t id, uint64_t view_id, ElarisLadybirdView** out_view);
/* Closes a session once no view or transfer uses it. Returns 1 while its helpers are still stopping; call again after
 * pumping. */
int32_t elaris_ladybird_close_session(ElarisLadybird*, uint64_t id);
/* What a session does with prompts, by JSON: the permissions it blocks, a site's decision, force dark, autoplay and
 * content blocking. A session blocks every prompt until its profile's policy arrives. */
int32_t elaris_ladybird_set_session_permission_defaults(ElarisLadybird*, uint64_t id, char const* json);
int32_t elaris_ladybird_set_session_site_permission(ElarisLadybird*, uint64_t id, char const* site, char const* key,
                                                    int32_t choice);
int32_t elaris_ladybird_set_session_force_dark(ElarisLadybird*, uint64_t id, int32_t enabled, char const* json);
int32_t elaris_ladybird_set_session_autoplay(ElarisLadybird*, uint64_t id, int32_t default_policy, char const* json);
int32_t elaris_ladybird_set_session_content_blocking(ElarisLadybird*, uint64_t id, int32_t enabled, char const* json);
int32_t elaris_ladybird_set_session_shields_rules(ElarisLadybird*, uint64_t id, char const* rules);
int32_t elaris_ladybird_set_view_shields(ElarisLadybirdView*, int32_t enabled, char const* disabled_hosts_json,
                                         char const* rules);
/* Clears a session's data while its views stay open; other sessions are untouched. */
int32_t elaris_ladybird_clear_session_data(ElarisLadybird*, uint64_t id, int64_t since_ms, int32_t flags,
                                           uint64_t request_id);
/* Transfers in a session's own network context. They never reach another session's history or directory. */
int32_t elaris_ladybird_session_start_download(ElarisLadybird*, uint64_t session_id, char const* url,
                                               char const* suggested_filename, char const* directory,
                                               uint64_t* download_id);
int32_t elaris_ladybird_session_start_download_to(ElarisLadybird*, uint64_t session_id, char const* url,
                                                  char const* destination, uint64_t* download_id);
int32_t elaris_ladybird_pause_session_download(ElarisLadybird*, uint64_t session_id, uint64_t download_id,
                                               int32_t pause);
int32_t elaris_ladybird_cancel_session_download(ElarisLadybird*, uint64_t session_id, uint64_t download_id);
enum {
    ELARIS_LADYBIRD_CLEAR_CACHE = 1,
    ELARIS_LADYBIRD_CLEAR_SITE_DATA = 2,
    ELARIS_LADYBIRD_CLEAR_DOWNLOAD_HISTORY = 4,
};
/* Clears the selected engine data last used at or after since_ms (Unix milliseconds; negative clears all
 * time). Completion arrives as BROWSING_DATA_CLEARED with the same request id. */
int32_t elaris_ladybird_clear_browsing_data(ElarisLadybird*, int64_t since_ms, int32_t flags, uint64_t request_id);
/* Describes every Ladybird process, as Ladybird's Task Manager shows them, in a JSON array written to *out_json. Each
 * entry is {"id", "pid", "kind", "private", "title", "site", "owner", "cpu", "memory", "spare", "tabs", "frames"}:
 * "id" is the process's child ID, which never names another process, "kind" its process name, "site" the site it
 * works for (empty for none), "owner" the child ID of the process it works for (null for none), "memory" bytes, and
 * "cpu" percent of one core. "tabs" are [{"view", "title"}] with the host's view id, or 0 for a view Elaris does not
 * own, and "frames" are [{"name", "url", "sandboxed"}]. Free the string with elaris_ladybird_free_string(). */
int32_t elaris_ladybird_processes(ElarisLadybird*, char** out_json);
/* Ends the process with this child ID; a process that is already gone counts as ended. */
int32_t elaris_ladybird_end_process(ElarisLadybird*, uint64_t child_id);
void elaris_ladybird_free_string(char*);
int32_t elaris_ladybird_set_spare_renderer(ElarisLadybird*, int32_t enabled);
/* Replaces the autoplay default and site exceptions. Policies are 0 allow, 1 block audio, 2 block all;
 * json is an array of [origin, policy] rows. */
int32_t elaris_ladybird_set_autoplay(ElarisLadybird*, int32_t default_policy, char const* json);
/* Turns force dark mode on or off: pages without a dark theme of their own are darkened. */
int32_t elaris_ladybird_set_force_dark(ElarisLadybird*, int32_t enabled, char const* site_overrides_json);
int32_t elaris_ladybird_set_private_force_dark(ElarisLadybird*, int32_t enabled, char const* site_overrides_json);
/* Legacy profile settings only: these do not fetch lists or configure live sessions. */
int32_t elaris_ladybird_set_content_blocking(ElarisLadybird*, int32_t enabled, char const* json);
/* Adds an HTTP(S) filter subscription to the legacy profile. */
int32_t elaris_ladybird_add_content_blocker_subscription(ElarisLadybird*, char const* url);
/* Reads user-added filter list identifiers, names, and subscription URLs as a JSON array. */
int32_t elaris_ladybird_shields_snapshot(ElarisLadybirdView*, int32_t logging, char** out_json);
int32_t elaris_ladybird_content_blocker_lists(ElarisLadybird*, char** out_json);
/* Removes a user-added subscription or local list and its managed list file. */
int32_t elaris_ladybird_remove_content_blocker_list(ElarisLadybird*, char const* identifier);
/* Imports a local filter list into Ladybird's managed profile storage. */
int32_t elaris_ladybird_import_content_blocker_list(ElarisLadybird*, char const* name, char const* contents);
/* Replaces the custom adblock rules applied to every page. */
int32_t elaris_ladybird_set_custom_content_blocker_filters(ElarisLadybird*, char const* filters);
/* Retire the private session after closing its views. Pump and retry on 1. Only 0 admits a new generation. */
int32_t elaris_ladybird_reset_private_session(ElarisLadybird*);
/* Sets the maximum frame rate reported to pages and used by Ladybird's compositor. */
int32_t elaris_ladybird_set_display_refresh_rate(ElarisLadybirdView* view, double refresh_rate);
/* A display ID of zero uses timer-based pacing. */
int32_t elaris_ladybird_set_display_metadata(ElarisLadybirdView* view, uint32_t display_id, double refresh_rate);
int32_t elaris_ladybird_load(ElarisLadybirdView* view, const char* url);
/* Formats an HTTP(S) URL with Ladybird's spoof checks. Free the result with elaris_ladybird_free_string(). */
char* elaris_ladybird_display_address(const char* url, int32_t compact);
void elaris_ladybird_check_search_host(ElarisLadybirdView*, const char* input, uint64_t request_id);
int32_t elaris_ladybird_navigation_items(ElarisLadybirdView* view, int32_t direction, uint64_t request);
int32_t elaris_ladybird_traverse_to_step(ElarisLadybirdView* view, int32_t step);
int32_t elaris_ladybird_reload(ElarisLadybirdView* view);
int32_t elaris_ladybird_reload_bypassing_cache(ElarisLadybirdView* view);
/* Opens the page's highlighted source in a new tab, reported as an ELARIS_LADYBIRD_POPUP. */
int32_t elaris_ladybird_view_source(ElarisLadybirdView* view);
int32_t elaris_ladybird_set_zoom(ElarisLadybirdView* view, double zoom);
int32_t elaris_ladybird_stop_loading(ElarisLadybirdView* view);
/* Moves through the view's session history: -1 goes back, 1 forward. */
int32_t elaris_ladybird_traverse_history(ElarisLadybirdView* view, int32_t delta);
/* Whether the view is on screen. Hidden views stop painting and pages see document.hidden. */
int32_t elaris_ladybird_set_visible(ElarisLadybirdView* view, int32_t visible);
/* Sets the viewport in device pixels and the device pixel ratio (display scale) it is laid out at. */
#ifdef __APPLE__
// Main thread only, before dispatching a visible remote layer's resize to the owner.
void elaris_ladybird_schedule_resize(uint64_t view, int32_t width, int32_t height, double hz);
#endif
int32_t elaris_ladybird_resize(ElarisLadybirdView* view, int32_t width, int32_t height, double device_pixel_ratio);
/* Describes the frame on display, or returns ELARIS_LADYBIRD_NO_FRAME. */
int32_t elaris_ladybird_frame(ElarisLadybirdView* view, ElarisLadybirdFrame* out_frame);
/* Copies the frame on display into rgba, which holds exactly stride * height bytes of the frame
 * elaris_ladybird_frame() last described, and clears its damage. The copy is the caller's; no Ladybird memory
 * outlives this call. */
int32_t elaris_ladybird_copy_frame(ElarisLadybirdView* view, uint8_t* rgba, size_t length);
/* Whether this build can share frames with the host's GPU: macOS always, Linux when Ladybird was built with Vulkan
 * dmabuf images and Vulkan starts on this machine. Elaris shows frames through the CPU otherwise. */
int32_t elaris_ladybird_gpu_frames_supported(void);
/* Makes elaris_ladybird_gpu_frame() available for the view (macOS and Linux): frames are shared with the host's GPU
 * and sampled in place, with no CPU copy. */
int32_t elaris_ladybird_set_gpu_frames(ElarisLadybirdView* view, int32_t enabled);
/* Whether the Compositor shows the view's frames itself, in a remote layer (REMOTE_LAYER events), rather than
 * handing them to the host. macOS only. */
int32_t elaris_ladybird_set_remote_layer(ElarisLadybirdView* view, int32_t enabled);
/* Asks for a top-aligned 16:9 preview, at most 320 pixels wide, as a SNAPSHOT event. */
int32_t elaris_ladybird_request_snapshot(ElarisLadybirdView* view, uint64_t revision);
/* Returns a GPU frame or a status: NO_FRAME, BUSY, or BITMAP_FRAME (read with copy_frame). */
int32_t elaris_ladybird_gpu_frame(ElarisLadybirdView* view, ElarisLadybirdGpuFrame* out_frame);
/* Reports the newest frame serial the host's GPU has finished with (macOS: drawn; Linux: read), freeing the surfaces
 * of older frames. */
int32_t elaris_ladybird_release_frames(ElarisLadybirdView* view, uint64_t completed_serial);
int32_t elaris_ladybird_set_screen_origin(ElarisLadybirdView* view, int32_t x, int32_t y);
int32_t elaris_ladybird_mouse_event(ElarisLadybirdView* view, const ElarisLadybirdMouseEvent* event);
int32_t elaris_ladybird_pinch_event(ElarisLadybirdView* view, const ElarisLadybirdPinchEvent* event);

typedef enum {
    ELARIS_LADYBIRD_FILE_DRAG_START = 1, /* Files from another app entered the view. */
    ELARIS_LADYBIRD_FILE_DRAG_MOVE = 2,  /* The drag moved over the view. */
    ELARIS_LADYBIRD_FILE_DRAG_END = 3,   /* The drag left the view without a drop. */
    ELARIS_LADYBIRD_FILE_DRAG_DROP = 4,  /* The files were dropped at the point. */
} ElarisLadybirdFileDragType;

/* A file drag from another app, at device pixels from the view's top-left. paths holds the dragged local paths, each
 * ended by a NUL byte, as the file picker's reply does. Ladybird's drag protocol needs the files on START, so a DROP
 * or a MOVE that arrives without one starts the drag first. */
int32_t elaris_ladybird_file_drag_event(ElarisLadybirdView* view, ElarisLadybirdFileDragType type, int32_t x, int32_t y,
                                        int32_t modifiers, const uint8_t* paths, size_t length);

/* Answers the page's pointer lock request: granted once the host holds the pointer, or refused. */
int32_t elaris_ladybird_answer_pointer_lock(ElarisLadybirdView* view, int32_t granted);
/* Releases the pointer lock the page holds, as Escape does. The page hears of it as POINTER_LOCK with value 0. */
int32_t elaris_ladybird_release_pointer_lock(ElarisLadybirdView* view);
typedef enum {
    ELARIS_EDIT_COPY,
    ELARIS_EDIT_CUT,
    ELARIS_EDIT_SELECT_ALL,
    ELARIS_EDIT_MARK,
    ELARIS_EDIT_COMMIT,
} ElarisEdit;
int32_t elaris_ladybird_edit(ElarisLadybirdView*, ElarisEdit, const uint8_t* text, size_t length);

/* The clipboard a paste puts on the page. Each representation is left out when its length is zero: UTF-8 plain text
 * and HTML, and PNG image bytes. */
typedef struct ElarisLadybirdClipboard {
    const uint8_t* text;
    size_t text_length;
    const uint8_t* html;
    size_t html_length;
    const uint8_t* png;
    size_t png_length;
} ElarisLadybirdClipboard;

/* Pastes the clipboard into the view's focused field, as Ladybird's own paste does. With plain_text_only nonzero, only
 * the plain text is pasted. */
int32_t elaris_ladybird_paste(ElarisLadybirdView*, const ElarisLadybirdClipboard* clipboard, int32_t plain_text_only);
int32_t elaris_ladybird_discard_prepared(ElarisLadybirdView*, uint64_t request);
int32_t elaris_ladybird_load_prepared(ElarisLadybirdView*, uint64_t source, uint64_t request);
int32_t elaris_ladybird_open_context_target(ElarisLadybirdView*, uint64_t request, int32_t new_tab);
/* Keeps the link a context menu was opened on as a prepared navigation under the menu's request, for
 * elaris_ladybird_load_prepared to load in another view. */
int32_t elaris_ladybird_prepare_context_target(ElarisLadybirdView*, uint64_t request);
/* Opens the link a context menu was opened on in Peek, as a Shift click on it would. */
int32_t elaris_ladybird_peek_context_target(ElarisLadybirdView*, uint64_t request);
/* Raises ELARIS_LADYBIRD_CONTEXT_IMAGE with the image the context menu `request` was opened on. A menu
 * whose CONTEXT_MENU value has bit 128 set has one. */
int32_t elaris_ladybird_copy_context_image(ElarisLadybirdView*, uint64_t request);
/* Clicks the extension item `item_id` of the last context menu of the view, with `modifiers` as the bits of
 * Web::UIEvents::KeyModifier. */
int32_t elaris_ladybird_click_extension_menu_item(ElarisLadybirdView*, uint64_t item_id, uint32_t modifiers);
/* Applies a media context menu action to the media the menu was opened on. */
typedef enum {
    ELARIS_LADYBIRD_MEDIA_TOGGLE_PLAY = 1,
    ELARIS_LADYBIRD_MEDIA_TOGGLE_MUTE = 2,
    ELARIS_LADYBIRD_MEDIA_TOGGLE_PICTURE_IN_PICTURE = 3,
} ElarisLadybirdMediaAction;
int32_t elaris_ladybird_media_action(ElarisLadybirdView*, int32_t action);
typedef enum {
    ELARIS_PLAYBACK_PLAY = 1,
    ELARIS_PLAYBACK_PAUSE,
    ELARIS_PLAYBACK_PREVIOUS,
    ELARIS_PLAYBACK_NEXT,
    ELARIS_PLAYBACK_SEEK,
} ElarisPlaybackAction;
int32_t elaris_ladybird_playback(ElarisLadybirdView*, int32_t action, double seconds);
/* Mutes or unmutes every page of the view, including pages it loads later. */
int32_t elaris_ladybird_set_muted(ElarisLadybirdView*, int32_t muted);
/* Searches case-insensitively, highlights all matches, and reports the request ID with the result. */
int32_t elaris_ladybird_find(ElarisLadybirdView*, const char* query, uint64_t request_id);
int32_t elaris_ladybird_find_next(ElarisLadybirdView*, uint64_t request_id);
int32_t elaris_ladybird_find_previous(ElarisLadybirdView*, uint64_t request_id);
/* Borrowed UTF-8 credentials. A null username cancels; an empty username may be submitted. */
int32_t elaris_ladybird_reply_to_authentication(ElarisLadybirdView*, uint64_t request_id, const uint8_t* username,
                                                size_t username_size, const uint8_t* password, size_t password_size);
/* PAGE_DIALOG events carry the dialog kind in value and prompt default in selection. */
int32_t elaris_ladybird_reply_to_dialog(ElarisLadybirdView*, uint64_t request_id, int32_t accepted,
                                        const uint8_t* response, size_t response_size);
/* A null response cancels. File paths use the platform filesystem encoding, separated by NUL bytes. */
int32_t elaris_ladybird_reply_to_picker(ElarisLadybirdView*, uint64_t request_id, const uint8_t* response,
                                        size_t response_size);
int32_t elaris_ladybird_preflight_close(ElarisLadybirdView*);
int32_t elaris_ladybird_find_end(ElarisLadybirdView*);
/* Reads the current webpage selection and returns it asynchronously with the request ID. */
int32_t elaris_ladybird_selected_text(ElarisLadybirdView*, uint64_t request_id);
int32_t elaris_ladybird_pick_element(ElarisLadybirdView*, uint64_t request_id, int32_t x, int32_t y);
int32_t elaris_ladybird_preview_element(ElarisLadybirdView*, int32_t depth, int32_t x, int32_t y);
/* Saves a PNG of the visible page, or of the whole page when full is nonzero, to the download directory. */
int32_t elaris_ladybird_take_screenshot(ElarisLadybirdView*, int32_t full);
/* Asks to put a hidden tab to sleep. Ladybird has its pages save their state, then answers with
 * ELARIS_LADYBIRD_DISCARD. With force nonzero, only a visible tab stays loaded: a tab Ladybird would keep, such as one
 * playing audio, sleeps too and keeps its history but not its sessionStorage. Once accepted, the host destroys the
 * view. */
int32_t elaris_ladybird_discard(ElarisLadybirdView*, int32_t memory_pressure, int32_t force);
/* Gives a new view with the sleeping tab's ID the history and state it had. Returns 1 when restored, 0 when there is
 * nothing to restore, and the host loads the page itself. */
int32_t elaris_ladybird_restore_discarded(ElarisLadybirdView*);
/* Forgets what a sleeping tab had, when it closes without waking. */
void elaris_ladybird_forget_discarded(uint64_t view_id);
/* Translates the page into language, or downloads what that needs when download is nonzero. An empty language shows
 * the page as it was. */
int32_t elaris_ladybird_translate(ElarisLadybirdView*, char const* language, int32_t download);
int32_t elaris_ladybird_key_event(ElarisLadybirdView* view, const ElarisLadybirdKeyEvent* event);
int32_t elaris_ladybird_set_focus(ElarisLadybirdView* view, int32_t focused);
/* Sets the colour scheme every page sees through prefers-color-scheme: nonzero for dark, zero for light. It is
 * Ladybird's website colour scheme setting, kept in the profile, so pages created later start in it too. */
int32_t elaris_ladybird_set_color_scheme(ElarisLadybird* bridge, int32_t dark);
/* The page text selection colour, as 0xAARRGGBB, for light and dark pages: open views now and later ones. */
int32_t elaris_ladybird_set_selection_colors(ElarisLadybird* bridge, uint32_t light, uint32_t dark);
/* Polls available Ladybird work without waiting; call regularly from the host event loop. */
int32_t elaris_ladybird_pump(ElarisLadybird* bridge);
/* Runs Ladybird work, blocking until there is some or timeout_us passes; a negative timeout waits until woken. For a
 * host that gives Ladybird a thread of its own. */
int32_t elaris_ladybird_wait(ElarisLadybird* bridge, int32_t timeout_us);
/* Wakes elaris_ladybird_wait from any thread. Create it on the bridge's thread; it stays safe to wake and destroy from
 * any thread, also after the bridge is gone. */
ElarisLadybirdWaker* elaris_ladybird_create_waker(ElarisLadybird* bridge);
void elaris_ladybird_wake(ElarisLadybirdWaker* waker);
void elaris_ladybird_destroy_waker(ElarisLadybirdWaker* waker);
void elaris_ladybird_destroy_view(ElarisLadybirdView* view);
void elaris_ladybird_destroy(ElarisLadybird* bridge);
const char* elaris_ladybird_last_error(void);

#ifdef __cplusplus
}
#endif
#endif
