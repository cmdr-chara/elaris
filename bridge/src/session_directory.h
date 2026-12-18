// SPDX-License-Identifier: GPL-3.0-only
#pragma once

#include <cerrno>
#include <cstring>
#include <dirent.h>
#include <fcntl.h>
#include <filesystem>
#include <sys/file.h>
#include <sys/stat.h>
#include <unistd.h>

/* What a native session clears in full, as the test hooks name it. */
enum class ClearCategory { SiteData, HttpCache };

namespace Elaris {

// The fixture root is trusted. Never resolve a child through a symlink or release
// the directory lock between opening Ladybird's stores and verifying cleanup.
class SessionDirectory {
  public:
    SessionDirectory() = default;
    SessionDirectory(SessionDirectory const&) = delete;
    SessionDirectory& operator=(SessionDirectory const&) = delete;
    ~SessionDirectory() {
        if (m_fd >= 0)
            ::close(m_fd);
    }

    bool acquire(std::filesystem::path const& path) {
        if (m_fd >= 0 || !path.is_absolute() || path.lexically_normal() != path ||
            !path.filename().string().starts_with("Identity-"))
            return false;
        int parent = open_directory(path.parent_path(), true);
        if (parent < 0)
            return false;
        auto name = path.filename();
        if (::mkdirat(parent, name.c_str(), 0700) == 0 || errno == EEXIST)
            m_fd = ::openat(parent, name.c_str(), directory_flags);
        ::close(parent);
        if (m_fd < 0 || ::flock(m_fd, LOCK_EX | LOCK_NB) || ::fstat(m_fd, &m_identity))
            return false;
        m_path = path;
        return valid();
    }

    bool valid() const {
        int current = open_directory(m_path);
        if (current < 0)
            return false;
        struct stat st{};
        bool same_root =
            !::fstat(current, &st) && same(st, m_identity) && st.st_uid == ::geteuid() && !(st.st_mode & 077);
        ::close(current);
        return same_root && walk(m_fd, Action::Validate);
    }

    bool clear_cache() const {
        return valid() && walk(m_fd, Action::Remove) && valid() && walk(m_fd, Action::Empty);
    }

    int fd() const {
        return m_fd;
    }

    // Where this directory was opened, which is where the session's files are, whatever the profile.
    std::filesystem::path const& path() const {
        return m_path;
    }

    // The ancestor rule on its own, so a test can feed it ownership this user cannot create.
    static bool trusts_ancestor(struct stat const& directory, struct stat const* child) {
        return ancestor_ok(directory, child);
    }

    // Whether `fd` is a directory only this user can use.
    static bool owned_private(int fd) {
        struct stat st{};
        return !::fstat(fd, &st) && st.st_uid == ::geteuid() && !(st.st_mode & 077);
    }

    static constexpr int directory_flags = O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC;

    // A directory only this user can use, created if missing, below ancestors others cannot replace.
    static int open_private_directory(std::filesystem::path const& path, bool create) {
        int parent = open_directory(path.parent_path(), true);
        if (parent < 0)
            return -1;
        if (create && ::mkdirat(parent, path.filename().c_str(), 0700) && errno != EEXIST) {
            ::close(parent);
            return -1;
        }
        int fd = ::openat(parent, path.filename().c_str(), directory_flags);
        ::close(parent);
        return fd >= 0 && !owned_private(fd) ? close_and_fail(fd) : fd;
    }

  private:
    enum class Action { Validate, Remove, Empty };

    // Stores and network children reopen files by path, so no other user may be able to rename or
    // replace anything above a root. Every directory on the way must belong to this user or root and be
    // closed to group and other writers. A sticky directory that others can write to only keeps them
    // from renaming entries they do not own, so it is trusted only for an entry this user owns.
    static bool ancestor_ok(struct stat const& directory, struct stat const* child) {
        if (directory.st_uid != ::geteuid() && directory.st_uid != 0)
            return false;
        if (!(directory.st_mode & 022))
            return true;
        return (directory.st_mode & S_ISVTX) && (!child || child->st_uid == ::geteuid());
    }

    // `trusted` also requires the final directory to be safe to create entries in.
    static int open_directory(std::filesystem::path const& path, bool trusted = false) {
        if (!path.is_absolute())
            return -1;
        int fd = ::open("/", directory_flags);
        struct stat parent{};
        if (fd >= 0 && trusted && ::fstat(fd, &parent))
            return close_and_fail(fd);
        for (auto const& part : path.relative_path()) {
            if (fd < 0)
                break;
            int child = ::openat(fd, part.c_str(), directory_flags);
            ::close(fd);
            fd = child;
            if (!trusted || fd < 0)
                continue;
            struct stat current{};
            if (::fstat(fd, &current) || !ancestor_ok(parent, &current))
                return close_and_fail(fd);
            parent = current;
        }
        if (trusted && fd >= 0 && !ancestor_ok(parent, nullptr))
            return close_and_fail(fd);
        return fd;
    }

    static int close_and_fail(int fd) {
        ::close(fd);
        return -1;
    }

    static bool same(struct stat const& a, struct stat const& b) {
        return a.st_dev == b.st_dev && a.st_ino == b.st_ino;
    }

    bool walk(int parent, Action action) const {
        int fd = ::openat(parent, ".", directory_flags);
        if (fd < 0)
            return false;
        DIR* dir = ::fdopendir(fd);
        if (!dir) {
            ::close(fd);
            return false;
        }
        bool ok = true;
        while (ok) {
            errno = 0;
            auto* entry = ::readdir(dir);
            if (!entry) {
                ok = !errno;
                break;
            }
            auto const* name = entry->d_name;
            if (!strcmp(name, ".") || !strcmp(name, ".."))
                continue;
            struct stat before{};
            if (action == Action::Empty || ::fstatat(parent, name, &before, AT_SYMLINK_NOFOLLOW) ||
                before.st_dev != m_identity.st_dev || before.st_uid != m_identity.st_uid) {
                ok = false;
                break;
            }
            bool directory = S_ISDIR(before.st_mode);
            if (directory) {
                int child = ::openat(parent, name, directory_flags);
                struct stat actual{};
                ok = child >= 0 && !::fstat(child, &actual) && same(before, actual) && walk(child, action);
                if (child >= 0)
                    ::close(child);
            } else {
                ok = S_ISREG(before.st_mode) && before.st_nlink == 1;
            }
            if (ok && action == Action::Remove) {
                struct stat current{};
                ok = !::fstatat(parent, name, &current, AT_SYMLINK_NOFOLLOW) && same(before, current) &&
                     (directory || current.st_nlink == 1) && !::unlinkat(parent, name, directory ? AT_REMOVEDIR : 0);
            }
        }
        return !::closedir(dir) && ok;
    }

    int m_fd{-1};
    struct stat m_identity{};
    std::filesystem::path m_path;
};

struct SessionRoots {
    SessionDirectory data;
    SessionDirectory cache;
    bool valid() const {
        return data.valid() && cache.valid();
    }
};

} // namespace Elaris
