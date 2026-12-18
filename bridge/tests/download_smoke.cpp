#include <algorithm>
#include <arpa/inet.h>
#include <atomic>
#include <cctype>
#include <chrono>
#include <csignal>
#include <cstdlib>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <map>
#include <memory>
#include <mutex>
#include <netinet/in.h>
#include <optional>
#include <spawn.h>
#include <string>
#include <string_view>
#include <sys/socket.h>
#include <sys/time.h>
#include <sys/wait.h>
#include <thread>
#include <unistd.h>
#include <utility>
#include <vector>

#include "../src/private_downloads.h"
#include "../src/session_directory.h"
#include "dev_options.h"
#include "private_session.h"

using namespace std::chrono_literals;
extern char** environ;

struct DownloadState {
    uint64_t id{};
    int32_t status{};
    uint64_t bytes{};
    uint64_t total{};
    bool has_total{};
    std::string url;
    std::string filename;
    std::string destination;
    std::string error;
    bool can_resume{};
};

struct Events {
    std::map<uint64_t, DownloadState> downloads;
    std::map<uint64_t, std::map<uint64_t, DownloadState>> session_downloads;
    /* Downloads the bridge marked private, which only private windows list. */
    std::map<uint64_t, DownloadState> private_downloads;
    std::map<uint64_t, std::string> titles;
    std::map<uint64_t, uint64_t> frames;
    std::map<uint64_t, uint64_t> callbacks;
    std::map<uint64_t, uint64_t> prompts;
    std::map<uint64_t, uint64_t> dialogs;
    std::map<uint64_t, uint64_t> popups;
    std::map<uint64_t, int> discarded;
    unsigned saved_permissions{};
    bool saw_unknown_length{};
};

static void on_event(void* context, ElarisLadybirdEvent const* event) {
    auto& events = *static_cast<Events*>(context);
    ++events.callbacks[event->view_id];
    if (event->kind == ELARIS_LADYBIRD_POPUP)
        events.popups[event->view_id] = event->request_id;
    if (event->kind == ELARIS_LADYBIRD_DISCARD)
        events.discarded[event->view_id] = event->value;
    if (event->kind == ELARIS_LADYBIRD_PAGE_DIALOG)
        events.dialogs[event->view_id] = event->request_id;
    if (event->kind == ELARIS_LADYBIRD_PERMISSION_PROMPT)
        events.prompts[event->view_id] = event->request_id;
    if (event->kind == ELARIS_LADYBIRD_PERMISSION_SAVED)
        ++events.saved_permissions;
    if (event->kind == ELARIS_LADYBIRD_TITLE) {
        events.titles[event->view_id] = event->text ? event->text : "";
        return;
    }
    if (event->kind == ELARIS_LADYBIRD_FRAME) {
        ++events.frames[event->view_id];
        return;
    }
    if (event->kind != ELARIS_LADYBIRD_DOWNLOAD)
        return;
    DownloadState state{
        .id = event->download_id,
        .status = event->download_status,
        .bytes = event->bytes_downloaded,
        .total = event->total_bytes,
        .has_total = event->has_total_bytes != 0,
        .url = event->text ? event->text : "",
        .filename = event->selection ? event->selection : "",
        .destination = event->destination ? event->destination : "",
        .error = event->error ? event->error : "",
        .can_resume = (event->value & 2) != 0,
    };
    events.saw_unknown_length |= state.status == ELARIS_LADYBIRD_DOWNLOAD_IN_PROGRESS && !state.has_total;
    if (event->request_id) {
        events.session_downloads[event->request_id][state.id] = std::move(state);
        return;
    }
    auto& store = (event->value & 1) ? events.private_downloads : events.downloads;
    store[state.id] = std::move(state);
}

class HttpFixture {
  public:
    HttpFixture() {
        m_listener = ::socket(AF_INET, SOCK_STREAM, 0);
        if (m_listener < 0) {
            m_error = "could not create local HTTP fixture socket";
            return;
        }
        int reuse = 1;
        setsockopt(m_listener, SOL_SOCKET, SO_REUSEADDR, &reuse, sizeof(reuse));
        sockaddr_in address{};
        address.sin_family = AF_INET;
        address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
        address.sin_port = 0;
        if (::bind(m_listener, reinterpret_cast<sockaddr*>(&address), sizeof(address)) != 0 ||
            listen(m_listener, 16) != 0) {
            m_error = "could not start local HTTP fixture server";
            close(m_listener);
            m_listener = -1;
            return;
        }
        socklen_t length = sizeof(address);
        if (getsockname(m_listener, reinterpret_cast<sockaddr*>(&address), &length) != 0) {
            m_error = "could not inspect local HTTP fixture server";
            close(m_listener);
            m_listener = -1;
            return;
        }
        m_base_url = "http://127.0.0.1:" + std::to_string(ntohs(address.sin_port));
        m_accept_thread = std::thread([this] { accept_connections(); });
        m_valid = true;
    }

    ~HttpFixture() {
        m_stopping = true;
        if (m_listener >= 0) {
            shutdown(m_listener, SHUT_RDWR);
            close(m_listener);
        }
        if (m_accept_thread.joinable())
            m_accept_thread.join();
        for (auto& worker : m_workers) {
            if (worker.joinable())
                worker.join();
        }
    }

    std::string url(std::string const& path) const {
        return m_base_url + path;
    }
    bool crossed_connection() const {
        return m_crossed_connection.load();
    }
    bool saw_session_download() const {
        return m_session_download.load();
    }
    bool valid() const {
        return m_valid;
    }
    std::string const& error() const {
        return m_error;
    }

  private:
    void accept_connections() {
        while (!m_stopping) {
            auto client = accept(m_listener, nullptr, nullptr);
            if (client < 0) {
                if (m_stopping)
                    break;
                continue;
            }
#ifdef SO_NOSIGPIPE
            int no_sigpipe = 1;
            setsockopt(client, SOL_SOCKET, SO_NOSIGPIPE, &no_sigpipe, sizeof(no_sigpipe));
#endif
            std::lock_guard lock(m_workers_lock);
            m_workers.emplace_back([this, client] { respond(client); });
        }
    }

    static bool send_all(int socket, char const* data, size_t size) {
        while (size > 0) {
#ifdef MSG_NOSIGNAL
            auto written = send(socket, data, size, MSG_NOSIGNAL);
#else
            auto written = send(socket, data, size, 0);
#endif
            if (written <= 0)
                return false;
            data += written;
            size -= static_cast<size_t>(written);
        }
        return true;
    }

    static std::string read_request(int socket) {
        std::string request;
        char buffer[2048];
        while (request.find("\r\n\r\n") == std::string::npos && request.size() < 16384) {
            auto count = recv(socket, buffer, sizeof(buffer), 0);
            if (count <= 0)
                break;
            request.append(buffer, static_cast<size_t>(count));
        }
        return request;
    }

    void respond(int socket) {
        auto request = read_request(socket);
        // Leave the connection available across the other identity's fetch. A fresh socket gets a new token.
        if (request.starts_with("GET /connection ")) {
            static std::atomic<unsigned> connections{};
            auto token = std::to_string(++connections);
            auto const* foreign_cookie = token == "1" ? "session=private" : "session=normal";
            timeval timeout{8, 0};
            if (setsockopt(socket, SOL_SOCKET, SO_RCVTIMEO, &timeout, sizeof(timeout))) {
                close(socket);
                return;
            }
            while (request.starts_with("GET /connection ")) {
                std::string response =
                    "HTTP/1.1 200 OK\r\nCache-Control: no-store\r\nConnection: keep-alive\r\nContent-Length: " +
                    std::to_string(token.size()) + "\r\n\r\n" + token;
                if (!send_all(socket, response.data(), response.size())) {
                    close(socket);
                    return;
                }
                request = read_request(socket);
                // Also catch a cross-session page load that closes the connection before its fetch.
                if (request.find(foreign_cookie) != std::string::npos)
                    m_crossed_connection = true;
            }
            if (request.empty()) {
                close(socket);
                return;
            }
        }
        auto first_space = request.find(' ');
        auto second_space = first_space == std::string::npos ? std::string::npos : request.find(' ', first_space + 1);
        auto path = first_space == std::string::npos || second_space == std::string::npos
                        ? std::string{}
                        : request.substr(first_space + 1, second_space - first_space - 1);

        if (path == "/privacy/redirect") {
            constexpr std::string_view response = "HTTP/1.1 302 Found\r\nLocation: /privacy/read\r\nCache-Control: "
                                                  "no-store\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            (void)send_all(socket, response.data(), response.size());
            close(socket);
            return;
        }
        constexpr std::string_view service_scope = "/privacy/service/scope/";
        if (path.starts_with(service_scope)) {
            auto route = std::string_view(path).substr(service_scope.size());
            std::string body;
            std::string_view content_type = "text/html";
            if (route == "alpha.js" || route == "beta.js") {
                content_type = "text/javascript";
                body = route == "alpha.js" ? "const owner = 'alpha';\n" : "const owner = 'beta';\n";
                body += R"JS(
const cacheName = 'service-probe';
const tokenURL = new URL('token', self.registration.scope);
self.addEventListener('install', event => {
    event.waitUntil(caches.open(cacheName).then(cache => cache.put(tokenURL, new Response(owner))));
});
self.addEventListener('fetch', event => {
    if (event.request.url === tokenURL.href)
        event.respondWith(caches.match(event.request).then(response => response ?? new Response('missing')));
});
)JS";
            } else if (route == "token") {
                content_type = "text/plain";
                body = "network";
            } else {
                body = R"HTML(<!doctype html><script>
async function probe() {
    const service = navigator.serviceWorker;
    if (!service)
        return 'absent';
    const route = location.pathname.split('/').pop();
    if (route === 'register-alpha' || route === 'register-beta') {
        const script = './' + route.slice('register-'.length) + '.js';
        await service.register(script);
        const registration = await service.ready;
        return registration.active.scriptURL === new URL(script, location.href).href
            ? 'active' : 'wrong-worker';
    }
    const registrations = await service.getRegistrations();
    const data = await caches.match(new URL('token', location.href));
    const token = await (await fetch('./token', {cache: 'no-store'})).text();
    const controller = service.controller?.scriptURL.split('/').pop() ?? 'none';
    return [registrations.length, controller, data ? await data.text() : 'empty', token].join(':');
}
probe().then(result => document.title = result, error => document.title = 'service:' + error.name + ':' + error.message);
</script>)HTML";
            }
            auto response =
                "HTTP/1.1 200 OK\r\nContent-Type: " + std::string(content_type) +
                "\r\nCache-Control: no-store\r\nConnection: close\r\nContent-Length: " + std::to_string(body.size()) +
                "\r\n\r\n" + body;
            (void)send_all(socket, response.data(), response.size());
            close(socket);
            return;
        }
        if (path == "/privacy/network-worker.js") {
            std::string body = R"JS(
fetch('/privacy/token').then(r => r.text()).then(token => {
    const request = indexedDB.open("identity", 1);
    request.onsuccess = () => {
        const db = request.result;
        const get = db.transaction("probe").objectStore("probe").get("owner");
        get.onsuccess = () => postMessage(token + ":" + (get.result ?? "empty"));
    };
    request.onerror = () => postMessage("open failed");
});
)JS";
            auto response = "HTTP/1.1 200 OK\r\nContent-Type: text/javascript\r\nCache-Control: "
                            "no-store\r\nConnection: close\r\nContent-Length: " +
                            std::to_string(body.size()) + "\r\n\r\n" + body;
            (void)send_all(socket, response.data(), response.size());
            close(socket);
            return;
        }
        if (path == "/worker.js" || path == "/cache-token") {
            static std::atomic<unsigned> requests{};
            bool worker = path == "/worker.js";
            std::string body =
                worker ? "let count=0; onconnect=e=>e.ports[0].postMessage(++count);" : std::to_string(++requests);
            std::string response = "HTTP/1.1 200 OK\r\nContent-Type: ";
            response += worker ? "text/javascript\r\nCache-Control: no-store"
                               : "text/plain\r\nCache-Control: public, max-age=3600";
            response += "\r\nConnection: close\r\nContent-Length: " + std::to_string(body.size()) + "\r\n\r\n" + body;
            (void)send_all(socket, response.data(), response.size());
            close(socket);
            return;
        }
        if (path.starts_with("/privacy/")) {
            auto headers = request.substr(0, request.find("\r\n\r\n"));
            std::transform(headers.begin(), headers.end(), headers.begin(),
                           [](unsigned char c) { return static_cast<char>(std::tolower(c)); });
            auto cookie = headers.find("\r\ncookie:");
            auto cookie_line = cookie == std::string::npos
                                   ? std::string{}
                                   : headers.substr(cookie, headers.find("\r\n", cookie + 2) - cookie);
            auto received = cookie_line.find("session=") == std::string::npos ? "empty" : "unexpected";
            auto value = cookie_line.find("session=");
            if (value != std::string::npos && cookie_line.find("session=", value + 1) == std::string::npos) {
                auto token = cookie_line.substr(value, cookie_line.find(';', value) - value);
                if (token == "session=normal")
                    received = "normal";
                if (token == "session=private")
                    received = "private";
            }
            std::string response = "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n"
                                   "Cache-Control: no-store\r\nConnection: close\r\n";
            std::string body = "<!doctype html><script>";
            if (path == "/privacy/normal" || path == "/privacy/private") {
                auto const value = path.substr(std::string("/privacy/").size());
                response += "Set-Cookie: session=" + value + "; Path=/; Max-Age=3600; HttpOnly\r\n";
                body += "localStorage.setItem('session','" + value +
                        "');"
                        "sessionStorage.setItem('session','" +
                        value + "');";
            }
            body += std::string("document.title = '") + received +
                    ":' + (localStorage.getItem('session') || 'empty') + "
                    "':' + (sessionStorage.getItem('session') || 'empty');</script>";
            if (path.starts_with("/privacy/opfs/"))
                body = R"HTML(<script>
async function probe() {
    const root = await navigator.storage.getDirectory();
    const value = location.pathname.split("/").pop();
    const handle = await root.getFileHandle("owner", {create: value !== "read"});
    if (value !== "read") {
        const writer = await handle.createWritable();
        await writer.write(value);
        await writer.close();
    }
    const file = await handle.getFile();
    return file.name + ":" + file.size + ":" + await file.text();
}
probe().then(t => document.title = t, e => document.title = e.name);
</script>)HTML";
            if (path.starts_with("/privacy/cache-storage/"))
                body = R"HTML(<script>
async function probe() {
    const cache = await caches.open("probe");
    const previous = await cache.match("/entry");
    if (previous) return "unexpected:" + await previous.text();
    await cache.put("/entry", new Response(location.pathname.split("/").pop()));
    return "stored:" + await (await cache.match("/entry")).text();
}
probe().then(t => document.title = t, e => document.title = e.name);
</script>)HTML";
            if (path == "/privacy/token")
                body = received;
            if (path == "/privacy/network-worker")
                body = R"HTML(<script>
const worker = new Worker("/privacy/network-worker.js");
worker.onmessage = e => document.title = "network:" + e.data;
</script>)HTML";
            if (path == "/privacy/auth-token" || path == "/privacy/challenge") {
                if (headers.find("\r\nauthorization:") == std::string::npos) {
                    if (path == "/privacy/challenge")
                        response = "HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"fixture\"\r\n"
                                   "Cache-Control: no-store\r\nConnection: close\r\n";
                    body = "anonymous";
                } else {
                    body = request.find("Basic YTph") != std::string::npos ? "alpha" : "unexpected";
                }
            }
            if (path == "/privacy/auth" || path == "/privacy/auth-challenge")
                body = R"HTML(<script>
const headers = location.hash === "#explicit" ? {Authorization:"Basic YTph"} : {};
fetch(location.pathname.endsWith("-challenge") ? "/privacy/challenge" : "/privacy/auth-token", {headers})
    .then(async r=>r.status+":"+await r.text())
    .then(t=>document.title="auth:"+t, e=>document.title="auth:"+e.name);
</script>)HTML";
            if (path == "/privacy/connection")
                body = R"HTML(<script>
async function probe() {
    const first = await (await fetch("/connection")).text();
    const second = await (await fetch("/connection")).text();
    document.title = "socket:" + first + ":" + second;
}
probe();
</script>)HTML";
            if (path == "/privacy/popup")
                body = R"HTML(<title>Open popup</title>
<button style="position:fixed;inset:0;width:100%;height:100%" onclick="window.open('/privacy/read')">Open</button>)HTML";
            if (path == "/privacy/dialog")
                body = R"HTML(<script>document.title = confirm("Continue?") ? "accepted" : "declined";</script>)HTML";
            if (path == "/privacy/permission" || path == "/privacy/permission-again")
                body = R"HTML(<script>
navigator.geolocation.getCurrentPosition(() => document.title="allowed",
    error => document.title="error:" + error.code);
</script>)HTML";
            if (path == "/privacy/worker")
                body = R"HTML(<script>
const worker = new SharedWorker("/worker.js");
worker.port.onmessage = e => document.title = "worker:" + e.data;
</script>)HTML";
            if (path == "/privacy/cache")
                body = R"HTML(<script>
fetch("/cache-token").then(r => r.text()).then(t => document.title = "cache:" + t);
</script>)HTML";
            if (path == "/privacy/blob")
                body = R"HTML(<script>
if (!location.hash) document.title = URL.createObjectURL(new Blob(["mine"]));
else fetch(location.hash.slice(1)).then(r => r.text()).then(t => document.title = t,
    () => document.title = "blocked");
</script>)HTML";
            if (path.starts_with("/privacy/channel/")) {
                body = R"HTML(<!doctype html><script>
const channel = new BroadcastChannel("isolation");
const role = location.pathname.split("/").pop();
if (role === "listen") {
    const seen = new Set();
    channel.onmessage = event => {
        seen.add(event.data);
        document.title = Array.from(seen).sort().join(",");
    };
    document.title = "listening";
} else {
    channel.postMessage(role);
    document.title = "sent";
}
</script>)HTML";
            }
            if (path.starts_with("/privacy/idb/")) {
                body = R"HTML(<!doctype html><script>
const request = indexedDB.open("identity", 1);
request.onupgradeneeded = () => request.result.createObjectStore("probe");
request.onerror = () => document.title = "open failed";
request.onsuccess = () => {
    const db = request.result;
    const tx = db.transaction("probe", "readwrite");
    const store = tx.objectStore("probe");
    const previous = store.get("owner");
    const value = location.pathname.split("/").pop();
    if (value === "busy") {
        const write = () => store.put("pending", "owner").onsuccess = () => {
            document.title = "writing";
            write();
        };
        write();
        return;
    }
    if (value !== "read") store.put(value, "owner");
    tx.onabort = () => document.title = "transaction aborted";
    tx.oncomplete = () => {
        db.close();
        document.title = "owner:" + (previous.result ?? "empty");
    };
};
</script>)HTML";
            }
            response += "Content-Length: " + std::to_string(body.size()) + "\r\n\r\n" + body;
            (void)send_all(socket, response.data(), response.size());
            close(socket);
            return;
        }

        if (path == "/missing") {
            auto response = "HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\nConnection: close\r\n\r\nnot found";
            (void)send_all(socket, response, strlen(response));
            close(socket);
            return;
        }

        if (path == "/link-page") {
            std::string body = "<!doctype html><title>Download Link</title><a href=\"/link-file\" "
                               "download=\"link-suggested.txt\" style=\"font-size:24px\">Download fixture</a>";
            auto header = "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\nContent-Length: " +
                          std::to_string(body.size()) + "\r\n\r\n";
            (void)send_all(socket, header.data(), header.size());
            (void)send_all(socket, body.data(), body.size());
            close(socket);
            return;
        }

        if (path == "/resumable") {
            serve_ranged(socket, request);
            return;
        }

        auto const is_unknown = path == "/unknown";
        auto const is_slow = path == "/slow" || path == "/slow-attachment";
        if (path == "/session-attachment")
            m_session_download = true;
        auto const is_attachment = path == "/session-attachment" || path == "/attachment" || path == "/slow-attachment";
        auto const size = is_slow ? 24U * 1024U * 1024U : path == "/large" ? 3U * 1024U * 1024U : 64U * 1024U;
        std::string headers = "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: application/octet-stream\r\n";
        if (!is_unknown)
            headers += "Content-Length: " + std::to_string(size) + "\r\n";
        if (is_attachment)
            headers += "Content-Disposition: attachment; filename=\"page-suggested.txt\"\r\n";
        headers += "\r\n";
        if (!send_all(socket, headers.data(), headers.size())) {
            close(socket);
            return;
        }

        std::string chunk(16U * 1024U, 'x');
        auto remaining = size;
        while (remaining > 0) {
            auto count = std::min(remaining, static_cast<unsigned>(chunk.size()));
            if (!send_all(socket, chunk.data(), count))
                break;
            remaining -= count;
            if (is_slow || path == "/large")
                std::this_thread::sleep_for(1ms);
        }
        shutdown(socket, SHUT_RDWR);
        close(socket);
    }

    // A slow file that honours one `Range: bytes=a-b` request, so a download can pause and resume.
    static void serve_ranged(int socket, std::string const& request) {
        constexpr uint64_t size = 8U * 1024U * 1024U;
        uint64_t first = 0;
        uint64_t last = size - 1;
        auto headers = request.substr(0, request.find("\r\n\r\n"));
        std::transform(headers.begin(), headers.end(), headers.begin(),
                       [](unsigned char c) { return static_cast<char>(std::tolower(c)); });
        constexpr std::string_view range_prefix = "\r\nrange: bytes=";
        auto range = headers.find(range_prefix);
        if (range != std::string::npos) {
            auto start = range + range_prefix.size();
            auto spec = headers.substr(start, headers.find("\r\n", start) - start);
            auto dash = spec.find('-');
            first = std::stoull(spec.substr(0, dash));
            if (dash + 1 < spec.size())
                last = std::min<uint64_t>(std::stoull(spec.substr(dash + 1)), size - 1);
        }
        std::string response = range == std::string::npos ? "HTTP/1.1 200 OK\r\n" : "HTTP/1.1 206 Partial Content\r\n";
        response += "Content-Disposition: attachment; filename=resume.bin\r\nConnection: close\r\nContent-Type: "
                    "application/octet-stream\r\nAccept-Ranges: bytes\r\n"
                    "ETag: \"resumable-v1\"\r\nCache-Control: no-store\r\n";
        response += "Content-Length: " + std::to_string(last - first + 1) + "\r\n";
        if (range != std::string::npos)
            response += "Content-Range: bytes " + std::to_string(first) + "-" + std::to_string(last) + "/" +
                        std::to_string(size) + "\r\n";
        response += "\r\n";
        if (send_all(socket, response.data(), response.size())) {
            std::string chunk(16U * 1024U, 'r');
            for (auto remaining = last - first + 1; remaining > 0;) {
                auto count = std::min<uint64_t>(remaining, chunk.size());
                if (!send_all(socket, chunk.data(), count))
                    break;
                remaining -= count;
                std::this_thread::sleep_for(1ms);
            }
        }
        shutdown(socket, SHUT_RDWR);
        close(socket);
    }

    int m_listener{-1};
    std::atomic<bool> m_stopping{};
    std::atomic<bool> m_session_download{};
    std::atomic<bool> m_crossed_connection{};
    std::string m_base_url;
    std::thread m_accept_thread;
    std::mutex m_workers_lock;
    std::vector<std::thread> m_workers;
    std::string m_error;
    bool m_valid{};
};

static bool check(int32_t result, char const* operation) {
    if (result == 0)
        return true;
    std::cerr << operation << " failed: " << elaris_ladybird_last_error() << '\n';
    return false;
}

template <typename Predicate>
static bool pump_until(ElarisLadybird* bridge, Predicate predicate, std::chrono::seconds timeout = 30s) {
    auto deadline = std::chrono::steady_clock::now() + timeout;
    while (!predicate()) {
        if (std::chrono::steady_clock::now() >= deadline || !check(elaris_ladybird_pump(bridge), "pump"))
            return false;
        std::this_thread::sleep_for(4ms);
    }
    return true;
}

static bool start(ElarisLadybird* bridge, std::string const& url, char const* filename, uint64_t& id) {
    return check(elaris_ladybird_start_download(bridge, url.c_str(), filename, &id), "start download");
}

static bool finished(Events const& events, uint64_t id, int32_t status) {
    auto it = events.downloads.find(id);
    return it != events.downloads.end() && it->second.status == status;
}

static bool has_temporary_download(std::filesystem::path const& directory, uintmax_t minimum_bytes = 0) {
    std::error_code error;
    std::filesystem::directory_iterator entry(directory, error);
    std::filesystem::directory_iterator end;
    while (!error && entry != end) {
        if (entry->path().extension() == ".download") {
            if (!minimum_bytes)
                return true;
            std::error_code size_error;
            auto size = entry->file_size(size_error);
            if (!size_error && size >= minimum_bytes)
                return true;
        }
        entry.increment(error);
    }
    return false;
}

// The generation held by this process for the recovery check. Counts below leave it out.
static std::filesystem::path g_live_generation;

static std::vector<std::filesystem::path> private_generations(std::filesystem::path const& downloads_dir) {
    std::vector<std::filesystem::path> found;
    auto root = downloads_dir.parent_path() / "profile" / "cache" / "PrivateDownloads";
    std::error_code error;
    for (std::filesystem::directory_iterator it(root, error), end; !error && it != end; it.increment(error)) {
        if (it->path() != g_live_generation && it->path().filename().string().starts_with("Private-"))
            found.push_back(it->path());
    }
    return found;
}

static bool private_partial(std::filesystem::path const& downloads_dir, uintmax_t minimum_bytes) {
    for (auto const& generation : private_generations(downloads_dir)) {
        if (has_temporary_download(generation, minimum_bytes))
            return true;
    }
    return false;
}

static bool test_private_session(ElarisLadybird* bridge, HttpFixture const& fixture, Events& events,
                                 std::filesystem::path const& downloads_dir) {
    using View = std::unique_ptr<ElarisLadybirdView, decltype(&elaris_ladybird_destroy_view)>;
    auto create = [&](uint64_t id, bool private_view) {
        ElarisLadybirdView* raw = nullptr;
        auto factory = private_view ? elaris_ladybird_test_create_private_view : elaris_ladybird_create_view;
        check(factory(bridge, id, &raw), "create privacy test view");
        return View(raw, elaris_ladybird_destroy_view);
    };
    auto load = [&](View const& view, uint64_t id, char const* route, char const* expected) {
        if (!view)
            return false;
        events.titles.erase(id);
        if (!check(elaris_ladybird_load(view.get(), fixture.url(route).c_str()), "load privacy probe"))
            return false;
        if (pump_until(bridge, [&] { return events.titles[id] == expected; }))
            return true;
        std::cerr << "Privacy probe " << route << " for view " << id << " expected " << expected << ", observed "
                  << events.titles[id] << '\n';
        return false;
    };

    auto normal = create(201, false);
    if (!load(normal, 201, "/privacy/normal", "empty:normal:normal") ||
        !load(normal, 201, "/privacy/read", "normal:normal:normal"))
        return false;
    auto first = create(202, true);
    auto second = create(203, true);
    if (!load(first, 202, "/privacy/read", "empty:empty:empty") ||
        !load(first, 202, "/privacy/private", "empty:private:private") ||
        !load(second, 203, "/privacy/read", "private:private:empty") ||
        !load(normal, 201, "/privacy/read", "normal:normal:normal"))
        return false;
    if (!load(normal, 201, "/privacy/idb/regular", "owner:empty") ||
        !load(first, 202, "/privacy/idb/private", "owner:empty") ||
        !load(second, 203, "/privacy/idb/read", "owner:private") ||
        !load(normal, 201, "/privacy/idb/read", "owner:regular"))
        return false;
    auto peer = create(208, false);
    if (!load(normal, 201, "/privacy/channel/listen", "listening") ||
        !load(first, 202, "/privacy/channel/listen", "listening") ||
        !load(peer, 208, "/privacy/channel/ordinary", "sent") ||
        !load(second, 203, "/privacy/channel/private", "sent") || !pump_until(bridge, [&] {
            return !events.titles[201].empty() && events.titles[201] != "listening" && !events.titles[202].empty() &&
                   events.titles[202] != "listening";
        }))
        return false;
    auto deadline = std::chrono::steady_clock::now() + 250ms;
    if (!pump_until(bridge, [&] { return std::chrono::steady_clock::now() >= deadline; }) ||
        events.titles[201] != "ordinary" || events.titles[202] != "private") {
        std::cerr << "Unexpected BroadcastChannel delivery: " << events.titles[201] << ", " << events.titles[202]
                  << '\n';
        return false;
    }
    peer.reset();
    auto const site = fixture.url("/");
    auto permission = [&](View const& view, char const* key, int32_t choice, int32_t expected) {
        int32_t result = -1;
        if (!check(elaris_ladybird_private_site_permission(view.get(), site.c_str(), key, choice, &result),
                   "private site permission"))
            return false;
        if (result == expected)
            return true;
        std::cerr << "Private microphone permission: expected " << expected << ", observed " << result << '\n';
        return false;
    };
    if (!permission(first, "microphone", -1, 0) || !permission(first, "microphone", 1, 1) ||
        !permission(second, "microphone", -1, 1) || !permission(second, "microphone", 2, 2) ||
        !permission(first, "microphone", -1, 2) || !permission(first, "microphone", 0, 0) ||
        !permission(second, "microphone", -1, 0) || !permission(first, "camera", -1, 0) ||
        !permission(first, "camera", 1, 1) || !permission(second, "camera", -1, 1) ||
        !permission(second, "camera", 0, 0) || !permission(first, "camera", -1, 0)) {
        std::cerr << "Private site permissions did not follow the shared session's settings\n";
        return false;
    }
    auto ordinary_permission = [&](int32_t choice) {
        return check(elaris_ladybird_set_permission(bridge, site.c_str(), "microphone", choice),
                     "ordinary site permission");
    };
    if (!ordinary_permission(2) || !permission(first, "microphone", 1, 2) || !ordinary_permission(0)) {
        std::cerr << "Private site permission did not respect the ordinary block\n";
        return false;
    }
    if (!permission(second, "microphone", -1, 0) || !permission(first, "microphone", 1, 1)) {
        std::cerr << "Private site permission stored a grant while the ordinary block was active\n";
        return false;
    }
    if (elaris_ladybird_test_reset_private_session(bridge) == 0) {
        std::cerr << "Private session reset succeeded while views remained open\n";
        return false;
    }
    first.reset();
    if (!load(second, 203, "/privacy/opfs/private", "owner:7:private") ||
        !load(second, 203, "/privacy/read-again", "private:private:empty"))
        return false;
    auto private_download = downloads_dir / "private-probe.bin";
    auto download_url = fixture.url("/small");
    if (!check(elaris_ladybird_test_start_private_download(second.get(), download_url.c_str(), "private-probe.bin"),
               "start private download"))
        return false;
    // The file and its private-download event arrive on separate pumps, so wait for both.
    if (!pump_until(bridge,
                    [&] { return std::filesystem::exists(private_download) && !events.private_downloads.empty(); })) {
        std::cerr << "Private download did not finish or was not reported as private\n";
        return false;
    }
    if (!events.downloads.empty()) {
        std::cerr << "Private download reached the ordinary download list\n";
        return false;
    }
    if (!elaris_ladybird_test_private_request_servers(bridge)) {
        std::cerr << "Privacy probe did not create a private RequestServer\n";
        return false;
    }
    auto active_path = downloads_dir / "private-active.bin";
    if (!check(elaris_ladybird_test_start_private_download(second.get(), fixture.url("/slow").c_str(),
                                                           "private-active.bin"),
               "start active private download") ||
        !pump_until(bridge, [&] { return private_partial(downloads_dir, 1); }) ||
        has_temporary_download(downloads_dir) || std::filesystem::exists(active_path)) {
        std::cerr << "Expected a private partial in the generation directory and none beside user files\n";
        return false;
    }
    second.reset();
    auto closed_callbacks = events.callbacks[203];
    ElarisLadybirdView* overlapping{};
    if (elaris_ladybird_reset_private_session(bridge) != 1 ||
        elaris_ladybird_create_private_view(bridge, 204, &overlapping) >= 0 || overlapping)
        return false;
    if (!check(elaris_ladybird_test_reset_private_session(bridge), "reset private browsing session"))
        return false;

    if (elaris_ladybird_test_private_request_servers(bridge)) {
        std::cerr << "A private RequestServer survived reset\n";
        return false;
    }
    if (!std::filesystem::exists(private_download)) {
        std::cerr << "Private reset removed a completed download\n";
        return false;
    }
    for (uint64_t id = 204; id < 207; ++id) {
        auto fresh = create(id, true);
        if (!load(fresh, id, "/privacy/opfs/read", "NotFoundError") ||
            !load(fresh, id, "/privacy/idb/read", "owner:empty") ||
            !load(fresh, id, "/privacy/read", "empty:empty:empty") || !permission(fresh, "microphone", -1, 0) ||
            !permission(fresh, "camera", -1, 0))
            return false;
        if (!load(fresh, id, "/privacy/private", "empty:private:private"))
            return false;
        fresh.reset();
        if (!check(elaris_ladybird_test_reset_private_session(bridge), "reset after reopening private session"))
            return false;
        if (elaris_ladybird_test_private_request_servers(bridge)) {
            std::cerr << "A private RequestServer survived a subsequent reset\n";
            return false;
        }
    }
    if (!load(normal, 201, "/privacy/read", "normal:normal:normal"))
        return false;
    if (std::filesystem::exists(active_path) || has_temporary_download(downloads_dir) ||
        !private_generations(downloads_dir).empty() || events.callbacks[203] != closed_callbacks ||
        !events.downloads.empty()) {
        std::cerr << "Private reset left download data or delivered callbacks from the closed session\n";
        return false;
    }
    return true;
}

// Nothing a private download touched may name it in files the profile keeps.
static bool profile_forgets(std::filesystem::path const& profile, std::vector<std::string> const& needles) {
    std::error_code error;
    for (std::filesystem::recursive_directory_iterator it(profile, error), end; !error && it != end;
         it.increment(error)) {
        if (!it->is_regular_file(error))
            continue;
        std::ifstream file(it->path(), std::ios::binary);
        std::string contents((std::istreambuf_iterator<char>(file)), std::istreambuf_iterator<char>());
        for (auto const& needle : needles) {
            if (contents.find(needle) != std::string::npos) {
                std::cerr << "profile file " << it->path() << " kept " << needle << '\n';
                return false;
            }
        }
    }
    return true;
}

static std::optional<std::filesystem::path> other_filesystem(std::filesystem::path const& root) {
    namespace fs = std::filesystem;
    auto mount = root / "other-filesystem";
    fs::create_directories(mount);
#if defined(__APPLE__)
    auto image = root / "other.dmg";
    auto create = "hdiutil create -quiet -size 64m -fs APFS -volname ElarisOther '" + image.string() + "'";
    auto attach = "hdiutil attach -quiet -nobrowse -mountpoint '" + mount.string() + "' '" + image.string() + "'";
    if (std::system(create.c_str()) || std::system(attach.c_str()))
        return std::nullopt;
#else
    // /dev/shm is a separate tmpfs on Linux.
    mount = fs::path("/dev/shm") / ("elaris-" + std::to_string(::getpid()));
    std::error_code error;
    fs::create_directories(mount, error);
    if (error)
        return std::nullopt;
#endif
    struct stat here{}, there{};
    if (::stat(root.c_str(), &here) || ::stat(mount.c_str(), &there) || here.st_dev == there.st_dev)
        return std::nullopt;
    return mount;
}

static void release_other_filesystem(std::filesystem::path const& mount) {
#if defined(__APPLE__)
    auto detach = "hdiutil detach -quiet -force '" + mount.string() + "'";
    (void)std::system(detach.c_str());
#else
    std::error_code error;
    std::filesystem::remove_all(mount, error);
#endif
}

static bool test_private_transfers(ElarisLadybird* bridge, HttpFixture const& fixture, Events& events,
                                   std::filesystem::path const& downloads_dir) {
    namespace fs = std::filesystem;
    auto root = downloads_dir.parent_path();
    auto other = other_filesystem(root);
    if (!other) {
        std::cerr << "could not create a second filesystem for the private transfer test\n";
        return false;
    }
    bool passed = false;
    ElarisLadybirdView* raw = nullptr;
    if (check(elaris_ladybird_test_create_private_view(bridge, 230, &raw), "create transfer view")) {
        auto find = [&](std::string const& name) -> DownloadState const* {
            for (auto const& [id, state] : events.private_downloads) {
                if (state.filename == name)
                    return &state;
            }
            return nullptr;
        };
        auto settled = [&](std::string const& name, int32_t status) {
            return pump_until(bridge, [&] {
                auto state = find(name);
                return state && state->status == status;
            });
        };
        auto leftovers = [&] { return has_temporary_download(*other) || private_partial(downloads_dir, 0); };
        auto begin = [&](char const* route, char const* name) {
            return check(elaris_ladybird_test_start_private_download(raw, fixture.url(route).c_str(), name),
                         "start private transfer");
        };
        passed = check(elaris_ladybird_set_download_directory(bridge, other->c_str()), "move downloads off device");

        // Completion across filesystems leaves one finished file and no partial on either side.
        passed = passed && begin("/small", "device.bin") && settled("device.bin", ELARIS_LADYBIRD_DOWNLOAD_COMPLETED) &&
                 fs::file_size(*other / "device.bin") == 64 * 1024 && !leftovers();
        if (!passed)
            std::cerr << "cross-device private completion failed\n";

        // A file that appeared at the destination first is not replaced.
        if (passed) {
            std::ofstream(*other / "taken.bin") << "mine";
            auto numbered = [&] {
                size_t count = 0;
                for (auto const& entry : fs::directory_iterator(*other))
                    count += entry.path().filename().string().starts_with("taken");
                return count == 2;
            };
            passed = begin("/small", "taken.bin") && pump_until(bridge, numbered) &&
                     fs::file_size(*other / "taken.bin") == 4 && !leftovers();
            if (!passed)
                std::cerr << "private download replaced or lost a colliding file\n";
        }

        // Cancelling removes the partial at once, while the generation is still live.
        if (passed) {
            passed =
                begin("/slow", "cancel.bin") && pump_until(bridge, [&] { return private_partial(downloads_dir, 1); });
            auto state = find("cancel.bin");
            passed = passed && state && check(elaris_ladybird_cancel_download(bridge, state->id), "cancel") &&
                     settled("cancel.bin", ELARIS_LADYBIRD_DOWNLOAD_CANCELLED) && !private_partial(downloads_dir, 0) &&
                     !fs::exists(*other / "cancel.bin") && !leftovers();
            if (!passed)
                std::cerr << "cancelling a private download left a partial\n";
        }

        // A destination that refuses the file fails the download and shows nothing finished.
        if (passed) {
            auto locked = *other / "locked";
            fs::create_directory(locked);
            fs::permissions(locked, fs::perms::owner_read | fs::perms::owner_exec);
            passed = check(elaris_ladybird_set_download_directory(bridge, locked.c_str()), "refuse destination");
            bool started = passed && elaris_ladybird_test_start_private_download(raw, fixture.url("/small").c_str(),
                                                                                 "refused.bin") == 0;
            passed = passed && (!started || settled("refused.bin", ELARIS_LADYBIRD_DOWNLOAD_FAILED)) &&
                     fs::is_empty(locked) && !private_partial(downloads_dir, 0);
            fs::permissions(locked, fs::perms::owner_all);
            if (!passed)
                std::cerr << "a refused private destination exposed a file or kept a partial: started=" << started
                          << " empty=" << fs::is_empty(locked) << " partial=" << private_partial(downloads_dir, 0)
                          << " error=" << elaris_ladybird_last_error() << '\n';
        }
    }
    (void)elaris_ladybird_set_download_directory(bridge, downloads_dir.c_str());
    if (raw)
        elaris_ladybird_destroy_view(raw);
    bool reset = check(elaris_ladybird_test_reset_private_session(bridge), "reset after transfers");
    release_other_filesystem(*other);
    if (!reset || !private_generations(downloads_dir).empty()) {
        std::cerr << "private reset left a generation directory\n";
        return false;
    }
    return passed && profile_forgets(root / "profile", {"device.bin", "taken.bin", "cancel.bin", "refused.bin",
                                                        "private-active.bin", "private-probe.bin"});
}

// Runs in a child that the test ends with SIGKILL, so nothing it owns is released in an orderly way.
static bool kill_child(ElarisLadybird* bridge, std::string const& origin, std::string_view phase,
                       std::filesystem::path const& profile, std::filesystem::path const& destination) {
    namespace fs = std::filesystem;
    if (phase == "kill-recover")
        return true;
    auto generations = profile / "cache" / "PrivateDownloads";
    auto partial = [&](uintmax_t minimum) {
        std::error_code error;
        for (fs::directory_iterator it(generations, error), end; !error && it != end; it.increment(error)) {
            if (has_temporary_download(it->path(), minimum))
                return true;
        }
        return false;
    };
    ElarisLadybirdView* raw = nullptr;
    if (!check(elaris_ladybird_set_download_directory(bridge, destination.c_str()), "destination") ||
        !check(elaris_ladybird_test_create_private_view(bridge, 240, &raw), "private view") ||
        !check(elaris_ladybird_test_start_private_download(raw, (origin + "/slow").c_str(), "kill.bin"), "download"))
        return false;
    constexpr auto complete = 24U * 1024U * 1024U;
    if (phase == "kill-active") {
        if (!pump_until(bridge, [&] { return partial(1); }))
            return false;
    } else if (phase == "kill-generation") {
        // The download is finished and moved, and the private generation is still live.
        if (!pump_until(bridge, [&] {
                std::error_code error;
                return fs::exists(destination / "kill.bin") &&
                       fs::file_size(destination / "kill.bin", error) == complete;
            }))
            return false;
    } else {
        // The parent ends this process while the finished partial is being moved.
        pump_until(bridge, [] { return false; }, 60s);
        return false;
    }
    ::raise(SIGKILL);
    return false;
}

static bool kill_probe(char** argv, std::string const& origin, std::filesystem::path const& root) {
    namespace fs = std::filesystem;
    constexpr auto complete = 24U * 1024U * 1024U;
    for (std::string stage : {"active", "transfer", "generation"}) {
        auto profile = root / ("kill-" + stage);
        fs::create_directories(profile / "cache");
        auto destination = profile / "Downloads";
        std::optional<fs::path> other;
        if (stage == "transfer") {
            auto mount_root = profile / "mount-root";
            fs::create_directories(mount_root);
            other = other_filesystem(mount_root);
            if (!other)
                return false;
            destination = *other / "dest";
        }
        fs::create_directories(destination);
        // Files a user could own that look like ours. None carries a generation's name, so none may go.
        auto decoys = {destination / ".Private-0123456789abcdef0123456789abcdef.1.0.download",
                       destination / ".p9.cafe.download", destination / "notes.download"};
        for (auto const& decoy : decoys)
            std::ofstream(decoy) << "user";
        setenv("ELARIS_TEST_DESTINATION", destination.c_str(), 1);

        auto spawn = [&](std::string phase) {
            std::string profile_text = profile.string(), origin_text = origin;
            char* args[]{argv[0], argv[1], profile_text.data(), origin_text.data(), phase.data(), nullptr};
            pid_t pid{};
            return posix_spawn(&pid, argv[0], nullptr, nullptr, args, environ) ? pid_t{-1} : pid;
        };
        auto hidden_copy = [&] {
            std::error_code error;
            for (fs::directory_iterator it(destination, error), end; !error && it != end; it.increment(error)) {
                auto name = it->path().filename().string();
                if (name.starts_with(".Private-") && name != ".Private-0123456789abcdef0123456789abcdef.1.0.download")
                    return true;
            }
            return false;
        };
        bool saw_copy = false;
        auto pid = spawn("kill-" + stage);
        int status{};
        if (pid < 0)
            return false;
        if (stage == "transfer") {
            // Poll tightly so the kill lands while the partial is moving. Either side of the move is valid.
            auto until = std::chrono::steady_clock::now() + 60s;
            while (std::chrono::steady_clock::now() < until && !saw_copy && !fs::exists(destination / "kill.bin") &&
                   waitpid(pid, &status, WNOHANG) == 0)
                saw_copy = hidden_copy();
            ::kill(pid, SIGKILL);
        }
        if (waitpid(pid, &status, 0) != pid || !WIFSIGNALED(status) || WTERMSIG(status) != SIGKILL) {
            std::cerr << "kill-" << stage << " was not ended by SIGKILL, status " << status << '\n';
            return false;
        }
        auto generations = profile / "cache" / "PrivateDownloads";
        auto count = [&] {
            size_t found = 0;
            std::error_code error;
            for (fs::directory_iterator it(generations, error), end; !error && it != end; it.increment(error))
                found += it->path().filename().string().starts_with("Private-");
            return found;
        };
        if (count() != 1) {
            std::cerr << "kill-" << stage << " left " << count() << " generation directories\n";
            return false;
        }
        // A new process finds the dead generation by its released lock and removes what it can prove is its own.
        auto recover = spawn("kill-recover");
        if (recover < 0 || waitpid(recover, &status, 0) != recover || !WIFEXITED(status) || WEXITSTATUS(status) != 0)
            return false;
        bool ok = count() == 0;
        std::error_code error;
        for (auto const& decoy : decoys)
            ok = ok && fs::exists(decoy);
        for (fs::directory_iterator it(destination, error), end; !error && it != end; it.increment(error)) {
            auto name = it->path().filename().string();
            bool decoy = std::any_of(decoys.begin(), decoys.end(), [&](auto const& d) { return d.filename() == name; });
            bool finished = name == "kill.bin" && fs::file_size(it->path()) == complete;
            if (!decoy && !finished) {
                std::cerr << "kill-" << stage << " kept " << name << '\n';
                ok = false;
            }
        }
        bool has_final = fs::exists(destination / "kill.bin");
        ok = ok && (stage != "active" || !has_final) && (stage != "generation" || has_final);
        std::cerr << "kill-" << stage << ": copy " << (saw_copy ? "in progress" : "not observed") << ", final file "
                  << (has_final ? "present" : "absent") << '\n';
        if (other)
            release_other_filesystem(*other);
        if (!ok) {
            std::cerr << "kill-" << stage << " recovery was wrong\n";
            return false;
        }
    }
    return true;
}

static bool test_remote_page_cannot_navigate_to_local_file(ElarisLadybird* bridge, Events& events,
                                                           std::filesystem::path const& test_root) {
    using View = std::unique_ptr<ElarisLadybirdView, decltype(&elaris_ladybird_destroy_view)>;
    auto secret_file = test_root / "file-boundary-secret.html";
    {
        std::ofstream secret(secret_file);
        secret << "<!doctype html><title>Local file secret</title>";
        if (!secret) {
            std::cerr << "could not create local file boundary fixture\n";
            return false;
        }
    }

    ElarisLadybirdView* raw_view = nullptr;
    if (!check(elaris_ladybird_create_view(bridge, 207, &raw_view), "create local file boundary view"))
        return false;
    View view(raw_view, elaris_ladybird_destroy_view);
    auto file_url = "file://" + std::filesystem::absolute(secret_file).generic_string();
    auto page = "data:text/html,<title>File boundary</title><script>"
                "setTimeout(()=>location.href='" +
                file_url + "',0);setTimeout(()=>document.title='File navigation blocked',500)</script>";
    events.titles.erase(207);
    if (!check(elaris_ladybird_load(view.get(), page.c_str()), "load local file boundary page"))
        return false;

    auto settled = pump_until(
        bridge,
        [&] { return events.titles[207] == "File navigation blocked" || events.titles[207] == "Local file secret"; },
        5s);
    std::error_code error;
    std::filesystem::remove(secret_file, error);
    if (!settled) {
        std::cerr << "local file boundary navigation did not settle\n";
        return false;
    }
    if (events.titles[207] != "File navigation blocked") {
        std::cerr << "a remote renderer navigated to a local file\n";
        return false;
    }
    return true;
}

static bool click_link(ElarisLadybirdView* link_view) {
    ElarisLadybirdMouseEvent click{};
    click.type = ELARIS_LADYBIRD_MOUSE_DOWN;
    click.x = 42;
    click.y = 20;
    click.button = ELARIS_LADYBIRD_BUTTON_PRIMARY;
    click.buttons = ELARIS_LADYBIRD_BUTTON_PRIMARY;
    click.click_count = 1;
    bool passed = check(elaris_ladybird_mouse_event(link_view, &click), "press link");
    click.type = ELARIS_LADYBIRD_MOUSE_UP;
    click.buttons = 0;
    return passed && check(elaris_ladybird_mouse_event(link_view, &click), "release link");
}

static constexpr int interrupted_after_fence = 73;
static constexpr int interrupted_in_write = 74;

static bool persistent_probe(ElarisLadybird* bridge, Events& events, std::string const& origin, std::string_view phase,
                             std::filesystem::path const& profile) {
    uint64_t a{}, b{}, duplicate{};
    if (!check(elaris_ladybird_test_open_session(bridge, 1, &a), "open A") ||
        !check(elaris_ladybird_test_open_session(bridge, 2, &b), "open B") || a == b ||
        elaris_ladybird_test_open_session(bridge, 1, &duplicate) == 0)
        return false;

    using View = std::unique_ptr<ElarisLadybirdView, decltype(&elaris_ladybird_destroy_view)>;
    auto open = [&](uint64_t id, uint64_t tab) {
        ElarisLadybirdView* view{};
        check(elaris_ladybird_session_view(bridge, id, tab, &view), "session view");
        return View(view, elaris_ladybird_destroy_view);
    };
    auto load = [&](View const& view, uint64_t tab, std::string const& route, std::string_view expected) {
        events.titles.erase(tab);
        if (view && check(elaris_ladybird_load(view.get(), (origin + "/privacy/" + route).c_str()), "navigate") &&
            pump_until(bridge, [&] { return events.titles[tab] == expected; }, 8s))
            return true;
        std::cerr << phase << " tab " << tab << " " << route << " expected " << expected << " got "
                  << events.titles[tab] << '\n';
        return false;
    };
    auto close_session = [&](uint64_t id) {
        int result{};
        return pump_until(
                   bridge,
                   [&] {
                       result = elaris_ladybird_close_session(bridge, id);
                       return result != 1;
                   },
                   5s) &&
               check(result, "retire session");
    };
    if (phase == "crashwrite") {
        // Both identities are open. Die inside a write to A's database, with B live and holding its own.
        auto two = open(b, 302);
        if (!two || !elaris_ladybird_test_session_stores(two.get(), 2, false))
            return false;
        elaris_ladybird_test_crash_in_session_write(bridge, a, interrupted_in_write);
        return false; // Only reached when the write could not be started.
    }
    if (phase == "recover") {
        // The next start finds A's interrupted transaction: it must open, keep what was committed, show none of the
        // rest, and leave B alone.
        auto one = open(a, 301);
        auto two = open(b, 302);
        if (!one || !two || !check(elaris_ladybird_test_session_database_intact(bridge, a), "A database") ||
            !check(elaris_ladybird_test_session_database_intact(bridge, b), "B database") ||
            !elaris_ladybird_test_session_stores(one.get(), 1, false) ||
            !elaris_ladybird_test_session_stores(two.get(), 2, false))
            return false;
        one.reset();
        two.reset();
        return close_session(a) && close_session(b);
    }
    if (phase == "permissions") {
        // Bulk settings belong to the ordinary session. Secondary sessions keep their own decisions.
        auto json = "[[\"" + origin + "\",\"geolocation\",1]]";
        auto url = origin + "/privacy/permission";
        ElarisLadybirdView* plain{};
        if (!check(elaris_ladybird_set_permissions(bridge, json.c_str()), "bulk permissions") ||
            !check(elaris_ladybird_create_view(bridge, 320, &plain), "ordinary view"))
            return false;
        View ordinary(plain, elaris_ladybird_destroy_view);
        auto one = open(a, 301);
        auto two = open(b, 302);
        events.prompts.clear();
        // A session whose profile has set no policy refuses every prompt instead of asking.
        bool closed = check(elaris_ladybird_load(one.get(), url.c_str()), "unconfigured A") &&
                      pump_until(bridge, [&] { return events.titles[301] == "error:1"; }, 8s) && !events.prompts[301];
        // Each session takes its own profile's defaults. A blocks location, B allows the prompt.
        closed = closed &&
                 check(elaris_ladybird_set_session_permission_defaults(bridge, a, "[\"location\"]"), "A defaults") &&
                 check(elaris_ladybird_set_session_permission_defaults(bridge, b, "[]"), "B defaults");
        events.titles.erase(301);
        bool granted = closed && check(elaris_ladybird_load(ordinary.get(), url.c_str()), "ordinary load") &&
                       pump_until(bridge, [&] { return events.titles[320] == "allowed"; }, 8s) && !events.prompts[320];
        bool isolated = granted && check(elaris_ladybird_load(one.get(), url.c_str()), "A") &&
                        check(elaris_ladybird_load(two.get(), url.c_str()), "B") &&
                        pump_until(
                            bridge, [&] { return events.prompts[302]; }, 8s) &&
                        pump_until(
                            bridge, [&] { return events.titles[301] == "error:1"; }, 8s) &&
                        !events.prompts[301] && events.titles[302] != "allowed";
        // Lift A's block: it prompts again, and B's policy never changed.
        isolated = isolated && check(elaris_ladybird_set_session_permission_defaults(bridge, a, "[]"), "A open");
        events.titles.erase(301);
        isolated = isolated && check(elaris_ladybird_load(one.get(), url.c_str()), "A again") &&
                   pump_until(bridge, [&] { return events.prompts[301]; }, 8s) && events.titles[301] != "allowed";
        // A delayed answer to a document that has since been replaced must not decide the new one.
        auto stale = events.prompts[301];
        events.titles.erase(301);
        bool delayed =
            isolated &&
            check(elaris_ladybird_load(one.get(), (origin + "/privacy/permission-again").c_str()), "second document");
        delayed =
            delayed && pump_until(bridge, [&] { return events.prompts[301] && events.prompts[301] != stale; }, 8s);
        auto fresh = events.prompts[301];
        delayed = delayed && check(elaris_ladybird_reply_to_permission(one.get(), stale, 1), "stale reply") &&
                  events.prompts[301] == fresh && events.titles[301] != "allowed" &&
                  check(elaris_ladybird_reply_to_permission(one.get(), fresh, 0), "dismiss fresh") &&
                  pump_until(bridge, [&] { return events.titles[301] == "error:1"; }, 8s);
        (void)elaris_ladybird_set_permission(bridge, origin.c_str(), "geolocation", 0);
        if (!granted || !isolated || !delayed)
            std::cerr << "permission ownership failed closed=" << closed << " granted=" << granted
                      << " isolated=" << isolated << " delayed=" << delayed << " prompts=" << events.prompts[301] << "/"
                      << events.prompts[302] << " titles=" << events.titles[301] << "/" << events.titles[302] << '\n';
        one.reset();
        two.reset();
        ordinary.reset();
        return granted && isolated && delayed && close_session(a) && close_session(b);
    }
    if (phase == "replace" || phase == "replace-control") {
        namespace fs = std::filesystem;
        auto cache = profile / "cache" / "Identity-1";
        auto moved = profile / "cache" / "moved";
        if (!fs::is_directory(cache))
            return false;
        // The control drops the guard, so the same swap must then reach the replacement directory.
        // That proves the first run fails because of the guard and not for an unrelated reason.
        bool control = phase == "replace-control";
        if (control && !check(elaris_ladybird_test_drop_storage_guard(bridge, a), "drop guard"))
            return false;
        fs::rename(cache, moved);
        fs::create_directory(cache);
        fs::permissions(cache, fs::perms::owner_all);
        auto view = open(a, 301);
        bool loaded = view &&
                      check(elaris_ladybird_load(view.get(), (origin + "/privacy/cache").c_str()), "navigate") &&
                      pump_until(bridge, [&] { return events.titles[301].starts_with("cache:"); }, 5s);
        bool untouched = fs::is_empty(cache);
        view.reset();
        bool retired = close_session(a) && close_session(b);
        fs::remove_all(cache);
        fs::rename(moved, cache);
        if (control)
            return loaded && !untouched && retired;
        if (loaded || !untouched)
            std::cerr << "a session loaded or wrote into a replaced cache root\n";
        return !loaded && untouched && retired;
    }
    if (phase == "outside-clear") {
        // A session whose roots belong to another profile, outside the application's own, and named like A's. Its
        // probes and its clear must look at its own files, never at A's, which hold data this phase must not touch.
        namespace fs = std::filesystem;
        auto outside = fs::path(profile).parent_path() / "outside";
        for (auto directory : {outside, outside / "data", outside / "cache"}) {
            fs::create_directories(directory);
            fs::permissions(directory, fs::perms::owner_all, fs::perm_options::replace);
        }
        auto data = (outside / "data" / "Identity-1").string();
        auto cache = (outside / "cache" / "Identity-1").string();
        uint64_t c{};
        auto three = [&](std::string_view what, unsigned expected, bool seed) {
            if (!check(elaris_ladybird_open_session_at(bridge, data.c_str(), cache.c_str(), &c), what.data()))
                return false;
            char root[512]{};
            if (!check(elaris_ladybird_test_session_data_root(bridge, c, root, sizeof root), "session data root") ||
                data != root) {
                std::cerr << "a session of another profile reports " << root << " as its data root\n";
                return false;
            }
            auto view = open(c, 303);
            bool stored = view && elaris_ladybird_test_session_stores(view.get(), expected, seed);
            view.reset();
            return stored;
        };
        if (!three("open outside session", 2, true) ||
            !check(elaris_ladybird_test_session_database_intact(bridge, c), "outside database"))
            return false;
        // Negative control: A's root is not the outside root, though they share a name.
        char own[512]{};
        if (!check(elaris_ladybird_test_session_data_root(bridge, a, own, sizeof own), "A data root") ||
            std::string(own) == data || !std::string(own).starts_with(profile.string()))
            return false;
        int result{};
        if (!pump_until(
                bridge,
                [&] {
                    result = elaris_ladybird_test_clear_session(bridge, c, ClearCategory::SiteData);
                    return result != 1;
                },
                5s) ||
            !check(result, "clear outside session"))
            return false;
        // Cleared where it lives, and A, which shares its name, kept everything.
        if (!three("reopen outside session", 0, false))
            return false;
        auto one = open(a, 301);
        if (!one || !elaris_ladybird_test_session_stores(one.get(), 1, false)) {
            std::cerr << "clearing another profile's session changed this one's data\n";
            return false;
        }
        one.reset();
        return close_session(c) && close_session(a) && close_session(b);
    }
    if (phase == "proxy" || phase == "tls") {
        auto one = open(a, 301);
        auto two = open(b, 302);
        if (!load(one, 301, "alpha", phase == "proxy" ? "proxy:alpha" : "reused") ||
            !load(two, 302, "beta", phase == "proxy" ? "proxy:beta" : "reused"))
            return false;
        one.reset();
        two.reset();
        return close_session(a) && close_session(b);
    }
    auto finish_clear = [&](ClearCategory category) {
        bool site = category == ClearCategory::SiteData;
        auto marker = profile / "data" / "Identity-1" / (site ? "ClearSiteData.pending" : "ClearHttpCache.pending");
        auto blocker = marker / "commit-blocker";
        int result{};
        auto drain = [&] {
            return pump_until(
                bridge,
                [&] {
                    result = elaris_ladybird_test_clear_session(bridge, a, category);
                    return result != 1;
                },
                5s);
        };
        auto reopen = [&] {
            auto old = a;
            return check(elaris_ladybird_test_open_session(bridge, 1, &a), "reopen A") && old != a;
        };
        ElarisLadybirdView* rejected{};
        if (!std::filesystem::create_directory(blocker) || !drain() || result >= 0 ||
            std::string_view(elaris_ladybird_last_error()) !=
                (site ? "cannot commit site data clear" : "cannot commit HTTP cache clear") ||
            !reopen() || elaris_ladybird_session_view(bridge, a, 307, &rejected) == 0 || rejected ||
            !std::filesystem::remove(blocker))
            return false;
        return drain() && check(result, "retry clear") && !std::filesystem::exists(marker) && reopen();
    };
    {
        auto two = open(b, 302);
        // A clear that cannot finish keeps its fence and says why, leaves B alone, and can be retried.
        auto obstructed = [&](ClearCategory category, auto plant, auto unplant, char const* expected, bool consumed,
                              bool fences) {
            bool site = category == ClearCategory::SiteData;
            auto marker = profile / "data" / "Identity-1" / (site ? "ClearSiteData.pending" : "ClearHttpCache.pending");
            int result{};
            auto drain = [&] {
                return pump_until(
                    bridge,
                    [&] {
                        result = elaris_ladybird_test_clear_session(bridge, a, category);
                        return result != 1;
                    },
                    5s);
            };
            ElarisLadybirdView* rejected{};
            bool failed =
                plant() && drain() && result < 0 && std::string_view(elaris_ladybird_last_error()) == expected;
            if (!failed)
                std::cerr << "obstructed clear: expected '" << expected << "' got '" << elaris_ladybird_last_error()
                          << "'\n";
            // The consumed session is gone, so reopening finds the surviving marker and stays fenced.
            if (failed && consumed) {
                auto old = a;
                failed = check(elaris_ladybird_test_open_session(bridge, 1, &a), "reopen fenced A") && old != a;
            }
            // Without a fence the clear refused before changing anything, so no marker may exist.
            bool fenced =
                failed && (fences ? std::filesystem::exists(marker) &&
                                        elaris_ladybird_session_view(bridge, a, 307, &rejected) != 0 && !rejected
                                  : !std::filesystem::exists(marker));
            bool unrelated = fenced && load(two, 302, "idb/beta", "owner:beta");
            unplant();
            bool retried = unrelated && drain() && result == 0 && !std::filesystem::exists(marker);
            if (!retried) {
                std::cerr << "obstructed clear '" << expected << "': failed=" << failed << " fenced=" << fenced
                          << " unrelated=" << unrelated << " result=" << result << " error='"
                          << elaris_ladybird_last_error() << "'\n";
                return false;
            }
            return check(elaris_ladybird_test_open_session(bridge, 1, &a), "reopen cleared A");
        };
        auto data_root = profile / "data" / "Identity-1";
        auto cache_root = profile / "cache" / "Identity-1";
        auto stray = data_root / "FileSystem" / "files" / "stray";
        auto linked = cache_root / "linked";
        auto original = cache_root / "original";
        if (phase == "clear") {
            // Run first: a failed clear leaves the identity fenced, which the next steps then retry.
            auto obstruct_all = [&] {
                return obstructed(
                           ClearCategory::SiteData, [&] { return std::ofstream(stray) << "x" ? true : false; },
                           [&] { std::filesystem::remove(stray); }, "file system contents clear incomplete", true,
                           true) &&
                       obstructed(
                           ClearCategory::HttpCache,
                           [&] {
                               std::ofstream(original) << "x";
                               std::error_code error;
                               std::filesystem::create_hard_link(original, linked, error);
                               return !error;
                           },
                           [&] {
                               std::filesystem::remove(linked);
                               std::filesystem::remove(original);
                           },
                           "cannot fence session", false, false);
            };
            if (!obstruct_all())
                return false;
        }
        if (phase == "clear" || phase == "interrupt" || phase == "resume") {
            ElarisLadybirdView* rejected{};
            if (phase != "resume") {
                auto active = open(a, 306);
                if (!load(active, 306, "idb/busy", "writing") ||
                    elaris_ladybird_test_clear_session(bridge, a, ClearCategory::SiteData) != 1)
                    return false;
            }
            if (elaris_ladybird_session_view(bridge, a, 307, &rejected) == 0 || rejected ||
                !load(two, 302, "idb/beta", "owner:beta"))
                return false;
            if (phase == "interrupt")
                ::_exit(interrupted_after_fence); // B remains live. Bypass all host and bridge destructors.
            if (!finish_clear(ClearCategory::SiteData))
                return false;
        }
        auto one = open(a, 301);
        if (!one || !two || elaris_ladybird_close_session(bridge, a) == 0)
            return false;
        bool seed = phase == "seed";
        bool cleared = !seed && phase != "read";
        if (!elaris_ladybird_test_session_stores(one.get(), cleared ? 0 : 1, seed) ||
            !elaris_ladybird_test_session_stores(two.get(), 2, seed)) {
            std::cerr << "Partition or HSTS mismatch " << phase << '\n';
            return false;
        }
        if (!load(one, 301, seed ? "opfs/alpha" : "opfs/read", cleared ? "NotFoundError" : "owner:5:alpha") ||
            !load(two, 302, seed ? "opfs/beta" : "opfs/read", "owner:4:beta"))
            return false;
        if (seed) {
            if (!load(one, 301, "cache-storage/alpha", "stored:alpha") ||
                !load(two, 302, "cache-storage/beta", "stored:beta"))
                return false;
            // Route a delayed answer after the host tab was replaced in a different session.
            auto dialog_url = origin + "/privacy/dialog";
            auto ask = [&](View const& view) {
                events.dialogs.erase(309);
                return view && check(elaris_ladybird_load(view.get(), dialog_url.c_str()), "ask") &&
                       pump_until(bridge, [&] { return events.dialogs[309] != 0; }, 5s);
            };
            auto replaced = open(a, 309);
            if (!ask(replaced))
                return false;
            auto stale = events.dialogs[309];
            replaced.reset();
            auto current = open(b, 309);
            if (!ask(current))
                return false;
            auto fresh = events.dialogs[309];
            if (stale == fresh ||
                !check(elaris_ladybird_reply_to_dialog(current.get(), stale, 1, nullptr, 0), "stale answer") ||
                events.dialogs[309] != fresh ||
                !check(elaris_ladybird_reply_to_dialog(current.get(), fresh, 0, nullptr, 0), "fresh answer") ||
                !pump_until(bridge, [&] { return events.titles[309] == "declined"; }, 5s))
                return false;
            current.reset();
            auto permission_url = origin + "/privacy/permission";
            if (!check(elaris_ladybird_set_session_permission_defaults(bridge, a, "[]"), "A defaults") ||
                !check(elaris_ladybird_set_session_permission_defaults(bridge, b, "[]"), "B defaults") ||
                !check(elaris_ladybird_load(one.get(), permission_url.c_str()), "permission A") ||
                !check(elaris_ladybird_load(two.get(), permission_url.c_str()), "permission B") ||
                !pump_until(bridge, [&] { return events.prompts[301] && events.prompts[302]; }, 8s)) {
                std::cerr << "Missing permission requests " << events.prompts[301] << "/" << events.prompts[302] << " "
                          << events.titles[301] << "/" << events.titles[302] << '\n';
                return false;
            }
            auto first = events.prompts[301];
            auto second = events.prompts[302];
            if (first == second || !check(elaris_ladybird_reply_to_permission(two.get(), first, 1), "wrong view") ||
                events.prompts[302] != second ||
                !check(elaris_ladybird_reply_to_permission(two.get(), second, 2), "deny B") ||
                !check(elaris_ladybird_reply_to_permission(one.get(), first, 1), "allow A") ||
                !pump_until(
                    bridge, [&] { return events.titles[301] == "allowed" && events.titles[302] == "error:1"; }, 8s) ||
                events.saved_permissions) {
                std::cerr << "Permission mismatch " << events.titles[301] << "/" << events.titles[302] << '\n';
                return false;
            }
            if (!load(one, 301, "normal", "empty:normal:normal") || !load(two, 302, "read", "empty:empty:empty") ||
                !load(two, 302, "private", "empty:private:private") || !load(one, 301, "idb/alpha", "owner:empty") ||
                !load(two, 302, "idb/beta", "owner:empty"))
                return false;
            if (!load(one, 301, "auth#explicit", "auth:200:alpha") || !load(two, 302, "auth", "auth:200:anonymous") ||
                !load(two, 302, "auth-challenge", "auth:401:anonymous") ||
                !load(one, 301, "connection", "socket:1:1") || !load(two, 302, "connection", "socket:2:2"))
                return false;
            if (!check(elaris_ladybird_resize(one.get(), 640, 480, 1), "size opener") ||
                !load(one, 301, "popup", "Open popup") ||
                !check(elaris_ladybird_set_focus(one.get(), 1), "focus opener") || !click_link(one.get()) ||
                !pump_until(bridge, [&] { return events.popups[301] != 0; }, 5s)) {
                std::cerr << "Popup did not open\n";
                return false;
            }
            ElarisLadybirdView* raw{};
            auto request = events.popups[301];
            if (!check(elaris_ladybird_adopt_popup(bridge, 302, request, 310, &raw), "wrong opener") || raw ||
                !check(elaris_ladybird_adopt_popup(bridge, 301, request, 310, &raw), "adopt A") || !raw)
                return false;
            View adopted(raw, elaris_ladybird_destroy_view);
            if (!pump_until(bridge, [&] { return events.titles[310] == "normal:normal:normal"; }, 5s)) {
                std::cerr << "Popup identity " << events.titles[310] << '\n';
                return false;
            }
            auto sleep = [&](View& view) {
                events.discarded.erase(310);
                if (!check(elaris_ladybird_set_visible(view.get(), 0), "hide A") ||
                    !check(elaris_ladybird_discard(view.get(), 1, 1), "discard A") ||
                    !pump_until(bridge, [&] { return events.discarded.contains(310); }, 5s) || !events.discarded[310])
                    return false;
                view.reset();
                return true;
            };
            if (!sleep(adopted))
                return false;
            auto wrong = open(b, 310);
            if (!wrong || elaris_ladybird_restore_discarded(wrong.get()) >= 0)
                return false;
            wrong.reset();
            auto awake = open(a, 310);
            events.titles.erase(310);
            if (!awake || elaris_ladybird_restore_discarded(awake.get()) != 1 ||
                !pump_until(
                    bridge,
                    [&] { // Forced discard permits losing sessionStorage, never inheriting B's.
                        return events.titles[310] == "normal:normal:normal" ||
                               events.titles[310] == "normal:normal:empty";
                    },
                    5s) ||
                !sleep(awake))
                return false;
            auto peer = open(a, 303);
            auto other = open(b, 304);
            if (!load(peer, 303, "read", "normal:normal:empty") || !load(other, 304, "read", "private:private:empty") ||
                !load(peer, 303, "idb/read", "owner:alpha") || !load(other, 304, "idb/read", "owner:beta") ||
                !load(one, 301, "channel/listen", "listening") || !load(two, 302, "channel/listen", "listening") ||
                !load(peer, 303, "channel/alpha", "sent") || !load(other, 304, "channel/beta", "sent"))
                return false;
            auto until = std::chrono::steady_clock::now() + 500ms;
            if (!pump_until(bridge, [&] { return std::chrono::steady_clock::now() >= until; }) ||
                events.titles[301] != "alpha" || events.titles[302] != "beta") {
                std::cerr << "persistent BroadcastChannel mismatch " << events.titles[301] << " / "
                          << events.titles[302] << '\n';
                return false;
            }
            if (!load(one, 301, "worker", "worker:1") || !load(peer, 303, "worker", "worker:2") ||
                !load(two, 302, "worker", "worker:1") || !load(other, 304, "worker", "worker:2"))
                return false;
            if (!load(one, 301, "cache", "cache:1") || !load(peer, 303, "cache", "cache:1") ||
                !load(two, 302, "cache", "cache:2") || !load(other, 304, "cache", "cache:2"))
                return false;
            if (!check(elaris_ladybird_load(one.get(), (origin + "/privacy/blob").c_str()), "create blob") ||
                !pump_until(bridge, [&] { return events.titles[301].starts_with("blob:"); }, 8s))
                return false;
            auto route = "blob#" + events.titles[301];
            if (!load(peer, 303, route, "mine") || !load(other, 304, route, "blocked"))
                return false;
            if (!check(elaris_ladybird_load(one.get(), (origin + "/slow-attachment").c_str()), "start A") ||
                !pump_until(bridge, [&] { return !events.session_downloads[a].empty(); }, 8s))
                return false;
            // A paused partial may be older than the application's orphan sweep threshold.
            auto directory =
                std::filesystem::path(events.session_downloads[a].begin()->second.destination).parent_path();
            std::filesystem::path partial;
            for (auto const& entry : std::filesystem::directory_iterator(directory)) {
                if (entry.path().extension() == ".download")
                    partial = entry.path();
            }
            if (partial.empty())
                return false;
            auto old_time = std::filesystem::file_time_type::clock::now() - 48h;
            std::filesystem::last_write_time(partial, old_time);
            auto unrelated = directory / "other.77.12345678-1234-1234-1234-123456789012.download";
            std::ofstream(unrelated) << "paused";
            std::filesystem::last_write_time(unrelated, old_time);
            if (!check(elaris_ladybird_load(two.get(), (origin + "/session-attachment").c_str()), "start B") ||
                !pump_until(
                    bridge, [&] { return !events.session_downloads[b].empty(); }, 8s) ||
                !std::filesystem::exists(partial) || !std::filesystem::remove(unrelated))
                return false;
            auto& transfer_a = events.session_downloads[a].begin()->second;
            auto& transfer_b = events.session_downloads[b].begin()->second;
            if (transfer_a.id != transfer_b.id || transfer_a.url != origin + "/slow-attachment" ||
                transfer_b.url != origin + "/session-attachment" || transfer_a.destination == transfer_b.destination ||
                elaris_ladybird_test_clear_session(bridge, a, ClearCategory::HttpCache) >= 0 ||
                elaris_ladybird_cancel_session_download(bridge, 0, transfer_a.id) == 0 ||
                !check(elaris_ladybird_cancel_session_download(bridge, a, transfer_a.id), "cancel A") ||
                !pump_until(
                    bridge,
                    [&] {
                        return transfer_a.status == ELARIS_LADYBIRD_DOWNLOAD_CANCELLED &&
                               transfer_b.status == ELARIS_LADYBIRD_DOWNLOAD_COMPLETED;
                    },
                    8s) ||
                !events.downloads.empty() || !events.private_downloads.empty() || std::filesystem::exists(partial) ||
                std::filesystem::exists(transfer_a.destination) || !std::filesystem::exists(transfer_b.destination)) {
                std::cerr << "Unexpected download ownership " << transfer_a.url << " " << transfer_a.status << " "
                          << transfer_b.url << " " << transfer_b.status << '\n';
                return false;
            }
            events.popups.erase(301);
            if (!load(one, 301, "popup", "Open popup") || !click_link(one.get()) ||
                !pump_until(
                    bridge, [&] { return events.popups[301] != 0; }, 5s) ||
                elaris_ladybird_test_clear_session(bridge, a, ClearCategory::HttpCache) != 1 ||
                elaris_ladybird_test_clear_session(bridge, a, ClearCategory::SiteData) >= 0 ||
                !check(elaris_ladybird_adopt_popup(bridge, 301, events.popups[301], 311, &raw), "expired popup") || raw)
                return false;
            one.reset();
            peer.reset();
            if (!load(two, 302, "cache", "cache:2") || !finish_clear(ClearCategory::HttpCache))
                return false;
            auto expired = open(a, 310);
            if (!expired || elaris_ladybird_restore_discarded(expired.get()) != 0)
                return false;
            one = open(a, 308);
            if (!load(one, 308, "cache", "cache:3") || !load(two, 302, "cache", "cache:2") ||
                !load(one, 308, "read", "normal:normal:empty") || !load(one, 308, "idb/read", "owner:alpha"))
                return false;
            uint64_t paused{};
            if (!check(elaris_ladybird_load(two.get(), (origin + "/resumable").c_str()), "start resumable B") ||
                !pump_until(bridge,
                            [&] {
                                for (auto const& [id, item] : events.session_downloads[b])
                                    if (item.url == origin + "/resumable" && item.can_resume && item.bytes > 0)
                                        return true;
                                return false;
                            }) ||
                !check(elaris_ladybird_test_pause_transfer(two.get(), true, &paused), "pause B") ||
                !pump_until(bridge, [&] {
                    return events.session_downloads[b][paused].status == ELARIS_LADYBIRD_DOWNLOAD_PAUSED;
                }))
                return false;
        } else {
            if (!load(one, 301, "permission", "allowed") || !load(two, 302, "permission", "error:1"))
                return false;
            if (!load(one, 301, "read", cleared ? "empty:empty:empty" : "normal:normal:empty") ||
                !load(two, 302, "read", "private:private:empty") ||
                !load(one, 301, "idb/read", cleared ? "owner:empty" : "owner:alpha") ||
                !load(two, 302, "idb/read", "owner:beta"))
                return false;
            if (phase == "resume" && !load(one, 301, "idb/alpha", "owner:empty"))
                return false;
            if (phase == "read") {
                uint64_t resumed{};
                if (elaris_ladybird_test_pause_transfer(one.get(), false, &resumed) == 0 ||
                    !check(elaris_ladybird_test_pause_transfer(two.get(), false, &resumed), "resume B after restart") ||
                    !pump_until(bridge, [&] {
                        return events.session_downloads[b][resumed].status == ELARIS_LADYBIRD_DOWNLOAD_COMPLETED;
                    }))
                    return false;
                std::ifstream saved(events.session_downloads[b][resumed].destination, std::ios::binary);
                std::string contents((std::istreambuf_iterator<char>(saved)), {});
                if (contents != std::string(8U * 1024U * 1024U, 'r') || !events.session_downloads[a].empty())
                    return false;
                if (!load(one, 301, "cache", "cache:3") || !load(two, 302, "cache", "cache:2"))
                    return false;
                for (bool network : {false, true}) {
                    if (!load(one, 301, "redirect", "normal:normal:empty") ||
                        !load(two, 302, "redirect", "private:private:empty"))
                        return false;
                    auto other = elaris_ladybird_test_session_child(two.get(), network, false);
                    // Child registration precedes automatic history restoration. Do not race the
                    // restored document with a new navigation issued as soon as the PID changes.
                    if (!network)
                        events.titles.erase(301);
                    auto lost = elaris_ladybird_test_session_child(one.get(), network, true);
                    if (!other || !lost || other == lost ||
                        !pump_until(
                            bridge,
                            [&] {
                                auto current = elaris_ladybird_test_session_child(one.get(), network, false);
                                return current && current != lost &&
                                       (network || events.titles[301] == "normal:normal:empty");
                            },
                            10s) ||
                        elaris_ladybird_test_session_child(two.get(), network, false) != other) {
                        std::cerr << "Child replacement failed network=" << network << " lost=" << lost
                                  << " other=" << other << " restored title=" << events.titles[301] << '\n';
                        return false;
                    }
                    if (!load(two, 302, "network-worker", "network:private:beta") ||
                        !load(one, 301, "network-worker", "network:normal:alpha") ||
                        !load(one, 301, "read", "normal:normal:empty") || !load(one, 301, "idb/read", "owner:alpha") ||
                        !load(two, 302, "idb/read", "owner:beta"))
                        return false;
                }
            }
        }
    }
    ElarisLadybirdView* stale{};
    return close_session(a) && elaris_ladybird_session_view(bridge, a, 305, &stale) != 0 && !stale && close_session(b);
}

// Run on a separate profile root from the download fixtures so worker events and HTTP state cannot affect them.
static bool service_worker_probe(ElarisLadybird* bridge, Events& events, std::string const& origin,
                                 std::string_view phase) {
    uint64_t a{}, b{};
    if (!check(elaris_ladybird_test_open_session(bridge, 1, &a), "open worker owner A") ||
        !check(elaris_ladybird_test_open_session(bridge, 2, &b), "open worker owner B") || a == b)
        return false;

    using View = std::unique_ptr<ElarisLadybirdView, decltype(&elaris_ladybird_destroy_view)>;
    auto open = [&](uint64_t session, uint64_t tab) {
        ElarisLadybirdView* view{};
        check(elaris_ladybird_session_view(bridge, session, tab, &view), "open worker view");
        return View(view, elaris_ladybird_destroy_view);
    };
    auto load = [&](View const& view, uint64_t tab, std::string_view route, std::string_view expected) {
        events.titles.erase(tab);
        auto url = origin + "/privacy/service/scope/" + std::string(route);
        if (view && check(elaris_ladybird_load(view.get(), url.c_str()), "load worker fixture") &&
            pump_until(bridge, [&] { return events.titles[tab] == expected; }, 10s))
            return true;
        std::cerr << phase << " tab " << tab << " " << route << " expected " << expected << " got "
                  << events.titles[tab] << '\n';
        return false;
    };
    auto drain = [&](uint64_t session, bool clear) {
        int32_t result{};
        // Ladybird allows an idle worker ten seconds to stop after its last client unloads.
        if (!pump_until(
                bridge,
                [&] {
                    result = clear ? elaris_ladybird_test_clear_session(bridge, session, ClearCategory::SiteData)
                                   : elaris_ladybird_close_session(bridge, session);
                    return result != 1;
                },
                20s)) {
            std::cerr << phase << " worker session " << session << " did not " << (clear ? "clear" : "retire") << '\n';
            return false;
        }
        return check(result, clear ? "clear worker site data" : "drain worker session");
    };
    constexpr std::string_view empty = "0:none:empty:network";
    constexpr std::string_view alpha = "1:alpha.js:alpha:alpha";
    constexpr std::string_view beta = "1:beta.js:beta:beta";
    auto one = open(a, 401);
    auto two = open(b, 402);
    if (phase == "service-seed") {
        // Query the same origin and scope while A has an active worker and B has not registered one.
        if (!load(one, 401, "register-alpha", "active") || !load(two, 402, "check", empty))
            return false;
        auto peer = open(a, 403);
        if (!load(peer, 403, "check", alpha) || !load(two, 402, "register-beta", "active") ||
            !load(two, 402, "check", beta) || !load(peer, 403, "check", alpha))
            return false;
    } else if (phase == "service-clear") {
        // Both must survive a fresh process, with matching script, controller, cache, and response.
        if (!load(one, 401, "check", alpha) || !load(two, 402, "check", beta))
            return false;
        if (elaris_ladybird_test_clear_session(bridge, a, ClearCategory::SiteData) != 1) {
            std::cerr << "Worker site-data clear did not wait for the active view\n";
            return false;
        }
        one.reset();
        if (!drain(a, true) || !check(elaris_ladybird_test_open_session(bridge, 1, &a), "reopen cleared worker owner"))
            return false;
        one = open(a, 401);
        if (!load(one, 401, "check", empty) || !load(two, 402, "check", beta))
            return false;
    } else if (phase != "service-verify" || !load(one, 401, "check", empty) || !load(two, 402, "check", beta)) {
        return false;
    }
    one.reset();
    two.reset();
    // A successful retirement acknowledges that the bridge no longer holds native session/worker resources.
    return drain(a, false) && drain(b, false);
}

static bool service_worker_restart_probe(char** argv, std::string origin) {
    auto profile = (std::filesystem::canonical(argv[2]) / "service-workers").string();
    std::filesystem::create_directories(profile);
    for (std::string phase : {"service-seed", "service-clear", "service-verify"}) {
        std::cerr << "Starting session phase: " << phase << '\n';
        char* args[]{argv[0], argv[1], profile.data(), origin.data(), phase.data(), nullptr};
        pid_t pid{};
        int status{};
        if (posix_spawn(&pid, argv[0], nullptr, nullptr, args, environ) || waitpid(pid, &status, 0) != pid ||
            !WIFEXITED(status) || WEXITSTATUS(status) != 0) {
            std::cerr << "Service worker isolation probe failed during " << phase << " status " << status << '\n';
            return false;
        }
    }
    return true;
}

// The parent keeps the same origin alive while each child starts a fresh engine.
static bool restart_probe(char** argv, std::string origin) {
    std::string profile = (std::filesystem::canonical(argv[2]) / "sessions").string();
    std::filesystem::create_directories(profile);
    for (std::string phase : {"permissions", "seed", "outside-clear", "read", "crashwrite", "recover", "interrupt",
                              "resume", "clear", "verify", "replace", "replace-control"}) {
        std::cerr << "Starting session phase: " << phase << '\n';
        char* args[]{argv[0], argv[1], profile.data(), origin.data(), phase.data(), nullptr};
        pid_t pid{};
        int status{};
        if (posix_spawn(&pid, argv[0], nullptr, nullptr, args, environ) || waitpid(pid, &status, 0) != pid ||
            !WIFEXITED(status) ||
            WEXITSTATUS(status) != (phase == "interrupt"    ? interrupted_after_fence
                                    : phase == "crashwrite" ? interrupted_in_write
                                                            : 0)) {
            std::cerr << "Persistent session probe failed during " << phase << " status " << status << '\n';
            return false;
        }
        if (phase == "seed") {
            auto data = std::filesystem::path(profile) / "data";
            for (auto file : {"Ladybird.db", "FileSystem/Index.db"}) {
                auto first = data / "Identity-1" / file;
                auto second = data / "Identity-2" / file;
                if (!std::filesystem::is_regular_file(first) || !std::filesystem::is_regular_file(second) ||
                    std::filesystem::equivalent(first, second))
                    return false;
            }
            std::filesystem::create_directory_symlink(data / "Identity-1", data / "Identity-3");
        }
    }
    return true;
}

static bool directory_probe(char* executable, std::filesystem::path const& fixture) {
    namespace fs = std::filesystem;
    auto path = fixture / "Identity-42";
    Elaris::SessionDirectory owner;
    if (!owner.acquire(path))
        return false;
    std::string name = path.string();
    char flag[] = "--try-lock";
    char* args[]{executable, flag, name.data(), nullptr};
    pid_t child{};
    int status{};
    if (posix_spawn(&child, executable, nullptr, nullptr, args, environ) || waitpid(child, &status, 0) != child ||
        !WIFEXITED(status) || WEXITSTATUS(status) != 0)
        return false;
    auto moved = fixture / "moved";
    fs::rename(path, moved);
    fs::create_directory(path);
    fs::permissions(path, fs::perms::owner_all);
    auto sentinel = path / "keep";
    std::ofstream(sentinel) << "unrelated";
    if (owner.clear_cache() || !fs::exists(sentinel))
        return false;
    fs::rename(path, fixture / "replacement");
    fs::rename(moved, path);
    auto outside = fixture / "replacement" / "keep";
    fs::create_hard_link(outside, path / "alias");
    if (owner.clear_cache() || !fs::exists(outside))
        return false;
    fs::remove(path / "alias");
    fs::create_directory_symlink(fixture / "replacement", path / "alias");
    if (owner.clear_cache() || !fs::exists(outside))
        return false;
    fs::remove(path / "alias");
    fs::create_directory(path / "owned");
    std::ofstream(path / "owned" / "file") << "cache";
    if (!owner.clear_cache() || !fs::is_empty(path) || !fs::exists(outside))
        return false;
    // Another user could rename a directory above the root while stores reopen files by path.
    auto open_parent = fixture / "open-parent";
    fs::create_directory(open_parent);
    fs::permissions(open_parent, fs::perms::owner_all | fs::perms::group_write | fs::perms::others_write);
    Elaris::SessionDirectory exposed;
    if (exposed.acquire(open_parent / "Identity-43") || fs::exists(open_parent / "Identity-43"))
        return false;
    // Sticky stops others renaming entries they do not own, so it vouches only for this user's entries.
    struct stat sticky{}, mine{}, theirs{}, closed_directory{};
    sticky.st_uid = ::geteuid();
    sticky.st_mode = S_IFDIR | 01777;
    mine.st_uid = ::geteuid();
    theirs.st_uid = ::geteuid() + 1;
    closed_directory.st_uid = ::geteuid();
    closed_directory.st_mode = S_IFDIR | 0755;
    if (!Elaris::SessionDirectory::trusts_ancestor(sticky, &mine) ||
        Elaris::SessionDirectory::trusts_ancestor(sticky, &theirs) ||
        !Elaris::SessionDirectory::trusts_ancestor(closed_directory, &theirs))
        return false;
    sticky.st_mode = S_IFDIR | 0777;
    if (Elaris::SessionDirectory::trusts_ancestor(sticky, &mine))
        return false;
    fs::permissions(open_parent, fs::perms::owner_all);
    Elaris::SessionDirectory closed;
    return closed.acquire(open_parent / "Identity-43");
}

int main(int argc, char** argv) {
    if (argc == 3 && std::string_view(argv[1]) == "--try-lock") {
        Elaris::SessionDirectory contender;
        return contender.acquire(argv[2]) ? 1 : 0;
    }
    if (argc == 5)
        setenv("ELARIS_TEST_LOCATION", "1", 1);
    apply_dev_options_from_environment();
    if (argc == 5) {
        Events events;
        ElarisLadybird* bridge{};
        if (!check(elaris_ladybird_create(argv[1], argv[2], on_event, &events, &bridge), "session engine"))
            return 1;
        auto downloads = std::filesystem::path(argv[2]) / "Downloads";
        std::filesystem::create_directories(downloads);
        if (!check(elaris_ladybird_set_download_directory(bridge, downloads.c_str()), "isolate session downloads"))
            return 1;
        if (std::string_view(argv[4]).starts_with("service-")) {
            bool ok = service_worker_probe(bridge, events, argv[3], argv[4]);
            elaris_ladybird_destroy(bridge);
            return ok ? 0 : 1;
        }
        if (std::string_view(argv[4]).starts_with("kill-")) {
            auto destination = std::filesystem::path(std::getenv("ELARIS_TEST_DESTINATION"));
            bool ok = kill_child(bridge, argv[3], argv[4], argv[2], destination);
            elaris_ladybird_destroy(bridge);
            return ok ? 0 : 1;
        }
        if (std::string_view(argv[4]) == "tls" || std::string_view(argv[4]) == "proxy" ||
            std::string_view(argv[4]) == "replace" || std::string_view(argv[4]) == "replace-control" ||
            std::string_view(argv[4]) == "permissions" || std::string_view(argv[4]) == "outside-clear") {
            bool ok = persistent_probe(bridge, events, argv[3], argv[4], argv[2]);
            elaris_ladybird_destroy(bridge);
            return ok ? 0 : 1;
        }
        uint64_t alias{};
        bool ok = (std::string_view(argv[4]) == "seed" || elaris_ladybird_test_open_session(bridge, 3, &alias) != 0) &&
                  persistent_probe(bridge, events, argv[3], argv[4], argv[2]);
        elaris_ladybird_destroy(bridge);
        return ok && !std::filesystem::is_empty(downloads) ? 0 : 1;
    }
    if (argc != 3) {
        std::cerr << "usage: elaris_ladybird_download_smoke RESOURCE_DIR ISOLATED_TEST_ROOT\n";
        return 2;
    }

    auto root = std::filesystem::weakly_canonical(std::filesystem::absolute(argv[2]));
    auto profile = root / "profile";
    auto downloads_dir = root / "Downloads";
    auto home = std::getenv("HOME");
    std::error_code filesystem_error;
    if (home) {
        auto user_downloads = std::filesystem::weakly_canonical(std::filesystem::path(home) / "Downloads");
        auto relative = root.lexically_relative(user_downloads);
        if (relative.empty() || *relative.begin() != "..") {
            std::cerr << "download smoke root is inside the user's Downloads directory\n";
            return 1;
        }
    }
    if (profile == downloads_dir) {
        std::cerr << "download smoke paths are not isolated\n";
        return 1;
    }
    std::filesystem::remove_all(root, filesystem_error);
    if (filesystem_error) {
        std::cerr << "could not clear isolated download smoke root: " << filesystem_error.message() << '\n';
        return 1;
    }
    std::filesystem::create_directories(downloads_dir, filesystem_error);
    if (filesystem_error) {
        std::cerr << "could not create isolated Downloads directory: " << filesystem_error.message() << '\n';
        return 1;
    }
    std::filesystem::create_directories(profile, filesystem_error);
    if (filesystem_error) {
        std::cerr << "could not create isolated profile directory: " << filesystem_error.message() << '\n';
        return 1;
    }

    HttpFixture fixture;
    if (!fixture.valid()) {
        std::cerr << fixture.error() << '\n';
        return 1;
    }
    std::cerr << "Starting download smoke: directory ownership\n";
    if (!directory_probe(argv[0], root)) {
        std::cerr << "Session directory ownership failure\n";
        return 1;
    }
    std::cerr << "Starting download smoke: download termination recovery\n";
    if (!kill_probe(argv, fixture.url(""), root)) {
        std::cerr << "Private download termination recovery failure\n";
        return 1;
    }
    if (!restart_probe(argv, fixture.url("")) || !fixture.saw_session_download() || fixture.crossed_connection())
        return 1;
    if (!service_worker_restart_probe(argv, fixture.url("")))
        return 1;
    std::cerr << "Starting download smoke: private and ordinary downloads\n";
    // Directories an earlier process left: one nobody holds, one a live owner holds, one that is not ours.
    namespace fs = std::filesystem;
    auto private_root = profile / "cache" / "PrivateDownloads";
    fs::create_directories(profile / "cache");
    Elaris::PrivateDownloads live;
    if (!live.create(private_root)) {
        std::cerr << "could not create a live private generation\n";
        return 1;
    }
    g_live_generation = live.path();
    std::ofstream(live.path() / "held.download") << "live";
    auto abandoned = private_root / "Private-abandoned";
    auto foreign = private_root / "Unrelated";
    fs::create_directory(abandoned);
    fs::create_directory(foreign);
    fs::permissions(abandoned, fs::perms::owner_all);
    fs::permissions(foreign, fs::perms::owner_all);
    std::ofstream(abandoned / "left.download") << "abandoned";
    std::ofstream(foreign / "keep") << "unrelated";
    fs::create_symlink(foreign, private_root / "Private-link");
    Events events;
    ElarisLadybird* bridge = nullptr;
    if (!check(elaris_ladybird_create(argv[1], profile.c_str(), on_event, &events, &bridge), "initialize") ||
        !check(elaris_ladybird_set_download_directory(bridge, downloads_dir.c_str()), "isolate Downloads"))
        return 1;

    if (fs::exists(abandoned) || !fs::exists(live.path() / "held.download") || !fs::exists(foreign / "keep") ||
        !fs::is_symlink(private_root / "Private-link")) {
        std::cerr << "recovery removed a live or unrelated directory, or kept an abandoned one\n";
        return 1;
    }
    fs::remove(private_root / "Private-link");
    fs::remove(live.path() / "held.download");
    (void)live.remove(private_root);
    g_live_generation.clear();
    bool passed = test_remote_page_cannot_navigate_to_local_file(bridge, events, root) &&
                  test_private_session(bridge, fixture, events, downloads_dir) &&
                  test_private_transfers(bridge, fixture, events, downloads_dir);
    auto personal = downloads_dir / "personal.77.12345678-1234-1234-1234-123456789012.download";
    std::ofstream(personal) << "user file";
    std::filesystem::last_write_time(personal, std::filesystem::file_time_type::clock::now() - 48h);
    uint64_t unsafe_id{};
    passed = passed && start(bridge, fixture.url("/small"), "../../unsafe.txt", unsafe_id) &&
             pump_until(bridge, [&] { return finished(events, unsafe_id, ELARIS_LADYBIRD_DOWNLOAD_COMPLETED); });
    if (!std::filesystem::remove(personal)) {
        std::cerr << "Default downloader removed an unrelated file\n";
        passed = false;
    }
    auto unsafe = events.downloads[unsafe_id];
    if (passed &&
        (unsafe.filename != "unsafe.txt" || std::filesystem::path(unsafe.destination).parent_path() != downloads_dir ||
         !std::filesystem::exists(unsafe.destination))) {
        std::cerr << "unsafe filename escaped the isolated destination or did not complete\n";
        passed = false;
    }

    uint64_t duplicate_one{};
    uint64_t duplicate_two{};
    passed = passed && start(bridge, fixture.url("/large"), "same.bin", duplicate_one) &&
             start(bridge, fixture.url("/large"), "same.bin", duplicate_two) && pump_until(bridge, [&] {
                 return finished(events, duplicate_one, ELARIS_LADYBIRD_DOWNLOAD_COMPLETED) &&
                        finished(events, duplicate_two, ELARIS_LADYBIRD_DOWNLOAD_COMPLETED);
             });
    if (passed && events.downloads[duplicate_one].destination == events.downloads[duplicate_two].destination) {
        std::cerr << "duplicate downloads overwrote one another\n";
        passed = false;
    }

    uint64_t unknown_id{};
    passed = passed && start(bridge, fixture.url("/unknown"), "unknown.bin", unknown_id) &&
             pump_until(bridge, [&] { return finished(events, unknown_id, ELARIS_LADYBIRD_DOWNLOAD_COMPLETED); });
    if (passed && !events.saw_unknown_length) {
        std::cerr << "unknown content length was never reported as unknown\n";
        passed = false;
    }

    ElarisLadybirdView* link_view = nullptr;
    if (passed)
        passed = check(elaris_ladybird_create_view(bridge, 98, &link_view), "create download link tab") &&
                 check(elaris_ladybird_resize(link_view, 640, 480, 1), "size download link tab") &&
                 check(elaris_ladybird_load(link_view, fixture.url("/link-page").c_str()), "load download link page") &&
                 pump_until(bridge, [&] { return events.titles[98] == "Download Link" && events.frames[98] > 0; });
    if (passed)
        passed = click_link(link_view);
    uint64_t link_download_id{};
    if (passed)
        passed = pump_until(bridge, [&] {
            for (auto const& [id, state] : events.downloads) {
                if (state.url.find("/link-file") != std::string::npos &&
                    state.status == ELARIS_LADYBIRD_DOWNLOAD_COMPLETED) {
                    link_download_id = id;
                    return true;
                }
            }
            return false;
        });
    if (passed && events.downloads[link_download_id].filename != "link-suggested.txt") {
        std::cerr << "download attribute filename did not reach the download observer\n";
        passed = false;
    }
    if (link_view)
        elaris_ladybird_destroy_view(link_view);

    uint64_t missing_id{};
    passed = passed && start(bridge, fixture.url("/missing"), "missing.bin", missing_id) &&
             pump_until(bridge, [&] { return finished(events, missing_id, ELARIS_LADYBIRD_DOWNLOAD_FAILED); });
    if (passed && events.downloads[missing_id].error.empty()) {
        std::cerr << "failed download did not report an error\n";
        passed = false;
    }
    if (passed &&
        (std::filesystem::exists(events.downloads[missing_id].destination) || has_temporary_download(downloads_dir))) {
        std::cerr << "failed download left a final or temporary file behind\n";
        passed = false;
    }

    uint64_t cancelled_id{};
    passed = passed && start(bridge, fixture.url("/slow"), "cancelled.bin", cancelled_id) && pump_until(bridge, [&] {
                 auto it = events.downloads.find(cancelled_id);
                 return it != events.downloads.end() && it->second.status == ELARIS_LADYBIRD_DOWNLOAD_IN_PROGRESS &&
                        it->second.bytes > 0;
             });
    if (passed)
        passed = check(elaris_ladybird_cancel_download(bridge, cancelled_id), "cancel download") &&
                 pump_until(bridge, [&] { return finished(events, cancelled_id, ELARIS_LADYBIRD_DOWNLOAD_CANCELLED); });
    if (passed && (std::filesystem::exists(events.downloads[cancelled_id].destination) ||
                   has_temporary_download(downloads_dir))) {
        std::cerr << "cancelled download left a final or temporary file behind\n";
        passed = false;
    }

    ElarisLadybirdView* view = nullptr;
    if (passed)
        passed = check(elaris_ladybird_create_view(bridge, 99, &view), "create download source tab") &&
                 check(elaris_ladybird_load(view, fixture.url("/slow-attachment").c_str()), "load attachment URL") &&
                 pump_until(bridge, [&] {
                     return std::any_of(events.downloads.begin(), events.downloads.end(), [](auto const& entry) {
                         auto const& state = entry.second;
                         return state.url.find("/slow-attachment") != std::string::npos &&
                                state.status == ELARIS_LADYBIRD_DOWNLOAD_IN_PROGRESS && state.bytes > 0;
                     });
                 });
    uint64_t attachment_id{};
    if (passed) {
        for (auto const& [id, state] : events.downloads) {
            if (state.url.find("/slow-attachment") != std::string::npos) {
                attachment_id = id;
                break;
            }
        }
        elaris_ladybird_destroy_view(view);
        passed =
            pump_until(bridge, [&] { return finished(events, attachment_id, ELARIS_LADYBIRD_DOWNLOAD_COMPLETED); });
        if (passed && events.downloads[attachment_id].filename != "page-suggested.txt") {
            std::cerr << "Content-Disposition filename did not reach the download observer\n";
            passed = false;
        }
    } else if (view) {
        elaris_ladybird_destroy_view(view);
    }

    uint64_t ranged_id{};
    passed = passed && start(bridge, fixture.url("/resumable"), "ranged.bin", ranged_id) && pump_until(bridge, [&] {
                 auto it = events.downloads.find(ranged_id);
                 return it != events.downloads.end() && it->second.can_resume && it->second.bytes > 0;
             });
    passed = passed && check(elaris_ladybird_pause_download(bridge, ranged_id, 1), "pause download") &&
             pump_until(bridge, [&] { return finished(events, ranged_id, ELARIS_LADYBIRD_DOWNLOAD_PAUSED); });
    passed = passed && check(elaris_ladybird_pause_download(bridge, ranged_id, 0), "resume download") &&
             pump_until(bridge, [&] { return finished(events, ranged_id, ELARIS_LADYBIRD_DOWNLOAD_COMPLETED); });
    if (passed) {
        auto const& ranged = events.downloads[ranged_id];
        std::error_code error;
        auto size = std::filesystem::file_size(ranged.destination, error);
        if (error || size != 8U * 1024U * 1024U) {
            std::cerr << "a paused and resumed download did not finish whole: " << size << " bytes\n";
            passed = false;
        }
    } else {
        auto const& ranged = events.downloads[ranged_id];
        std::cerr << "a resumable download did not pause and resume: status " << ranged.status << ", can resume "
                  << ranged.can_resume << ", " << ranged.bytes << " bytes, error '" << ranged.error << "'\n";
    }

    uint64_t shutdown_id{};
    if (passed)
        passed = start(bridge, fixture.url("/slow"), "shutdown.bin", shutdown_id) &&
                 pump_until(bridge,
                            [&] {
                                auto it = events.downloads.find(shutdown_id);
                                return it != events.downloads.end() &&
                                       it->second.status == ELARIS_LADYBIRD_DOWNLOAD_IN_PROGRESS &&
                                       it->second.bytes > 0;
                            }) &&
                 check(elaris_ladybird_cancel_active_downloads(bridge), "cancel on shutdown") &&
                 pump_until(bridge, [&] { return finished(events, shutdown_id, ELARIS_LADYBIRD_DOWNLOAD_CANCELLED); });
    if (passed && has_temporary_download(downloads_dir)) {
        std::cerr << "shutdown cancellation left a temporary file behind\n";
        passed = false;
    }

    uint64_t destroy_id{};
    if (passed)
        passed = start(bridge, fixture.url("/slow"), "destroy.bin", destroy_id) && pump_until(bridge, [&] {
                     auto it = events.downloads.find(destroy_id);
                     return it != events.downloads.end() && it->second.status == ELARIS_LADYBIRD_DOWNLOAD_IN_PROGRESS &&
                            it->second.bytes > 0;
                 });

    if (passed) {
        auto final_path = std::filesystem::path(events.downloads[destroy_id].destination);
        elaris_ladybird_destroy(bridge);
        bridge = nullptr;
        if (!finished(events, destroy_id, ELARIS_LADYBIRD_DOWNLOAD_CANCELLED) || std::filesystem::exists(final_path) ||
            has_temporary_download(downloads_dir)) {
            std::cerr << "destroying the bridge did not safely cancel the active download\n";
            passed = false;
        }
    }

    if (bridge)
        elaris_ladybird_destroy(bridge);
    std::filesystem::remove_all(root, filesystem_error);
    return passed ? 0 : 1;
}
