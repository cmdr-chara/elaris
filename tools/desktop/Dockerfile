FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979

ARG USER_UID=1000
ARG USER_GID=1000
ARG RUST_TOOLCHAIN=1.98.0
ARG RUSTUP_VERSION=1.29.4

# Build tools and the UI framework's X11 libraries, Mesa's software Vulkan driver, and the virtual display with its viewer.
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        build-essential ca-certificates curl git pkg-config python3 \
        libxkbcommon-dev libxkbcommon-x11-0 libvulkan1 mesa-vulkan-drivers libfontconfig1 \
        xvfb x11-utils x11vnc openbox novnc websockify \
    && rm -rf /var/lib/apt/lists/*

RUN groupadd --non-unique --gid "${USER_GID}" elaris \
    && useradd --non-unique --uid "${USER_UID}" --gid elaris --create-home --shell /bin/bash elaris

COPY entrypoint.sh /usr/local/bin/elaris-desktop-entrypoint
COPY openbox.xml /etc/elaris-desktop/openbox.xml
RUN chmod 0755 /usr/local/bin/elaris-desktop-entrypoint

USER elaris
WORKDIR /workspace
ENV HOME=/home/elaris \
    PATH=/home/elaris/.cargo/bin:${PATH} \
    CARGO_TARGET_DIR=/home/elaris/target

# Create the build directory as this user, so a new named volume inherits its ownership.
RUN mkdir -p /home/elaris/target

# `./elaris desktop` passes the channel from rust-toolchain.toml, so the image ships the same toolchain.
# rustup-init is pinned by version and SHA-256; rustup verifies the toolchain components it installs.
RUN set -eu; \
    case "$(uname -m)" in \
        x86_64) target=x86_64-unknown-linux-gnu; sha256=dd881cd289f588cae10e098b675fe77e2dc66cba7246a2ef2381f33a0f363c13 ;; \
        aarch64) target=aarch64-unknown-linux-gnu; sha256=62688ed6e38d7331725d3d7d6029811188350be85d74f07f6edf22929a8a9125 ;; \
        *) echo "unsupported architecture: $(uname -m)" >&2; exit 1 ;; \
    esac; \
    curl --proto '=https' --tlsv1.2 -fsSL -o /tmp/rustup-init \
        "https://static.rust-lang.org/rustup/archive/${RUSTUP_VERSION}/${target}/rustup-init"; \
    echo "${sha256}  /tmp/rustup-init" | sha256sum --check --strict; \
    chmod +x /tmp/rustup-init; \
    /tmp/rustup-init -y --profile minimal --default-toolchain "${RUST_TOOLCHAIN}" \
        --component rustfmt --component clippy; \
    rm /tmp/rustup-init

ENTRYPOINT ["/usr/local/bin/elaris-desktop-entrypoint"]
CMD ["./elaris", "run", "--ui"]
