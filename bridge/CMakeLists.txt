# Included through CMAKE_PROJECT_ladybird_INCLUDE. Defer target creation until
# Ladybird has declared its libraries, while keeping Ladybird the top-level
# project for its Rust rules and helper-process paths.
set(ELARIS_BRIDGE_DIR "${CMAKE_CURRENT_LIST_DIR}")

include("${ELARIS_BRIDGE_DIR}/Peek.cmake")

function(elaris_add_ladybird_bridge)
    elaris_patch_ladybird(peek
        Libraries/LibWeb/DOM/Element.cpp
        Libraries/LibWeb/DOM/Node.cpp
        Libraries/LibWeb/Page/EventHandler.cpp
        Libraries/LibWebView/WebContentPage.cpp
        Libraries/LibWebView/ViewImplementation.h
        # Tells the host that a passkey ceremony it showed succeeded, so the prompt can say so before it goes.
        Libraries/LibWebView/WorkerAgentManager.cpp
        Libraries/LibWebView/WorkerAgentManager.h
        Libraries/LibWebView/WebWorkerClient.cpp
        THEN passkey-ceremony-succeeded session-broadcast view-session-header download-session session-policies-network extension-resources extension-sandboxed-resources)
    # Only the default session owns the profile's extension registry.
    elaris_patch_ladybird(extension-sessions
        Libraries/LibWebView/ExtensionContentScripts.cpp
        Libraries/LibWebView/ExtensionTabs.cpp
        Libraries/LibWebView/ExtensionWebNavigation.cpp
        Libraries/LibWebView/ExtensionWebRequests.cpp
        Libraries/LibWebView/WebUI/ExtensionsUI.cpp)
    # A frame of an extension stays transparent over a page of another color scheme, as its prompts and icons expect.
    elaris_patch_ladybird(extension-frame-canvas Libraries/LibWeb/Painting/PaintingRustBridge.cpp)
    elaris_patch_ladybird(file-picker-document Libraries/LibWeb/Page/Page.cpp)
    elaris_patch_ladybird(external-url-host
        Libraries/LibWebView/ViewImplementation.cpp
        Libraries/LibWebView/HeadlessWebView.cpp
        Libraries/LibWebView/HeadlessWebView.h
        THEN view-session save-session session-policies-view)
    # The audio and camera servers get the platform devices, not the synthetic ones a manual headless view would pick.
    elaris_patch_ladybird(audio-output Libraries/LibWebView/HelperProcess.cpp THEN camera-source)
    # Tells the host whether a wheel event scrolled sideways, so a sideways swipe over a scroller does not go back.
    elaris_patch_ladybird(wheel-scroll-result
        Libraries/LibWebCommon/Page/EventResult.h
        Libraries/LibWeb/HTML/EventLoop/EventLoop.cpp
        Libraries/LibWeb/HTML/LocalNavigable.cpp
        Libraries/LibWeb/HTML/LocalNavigable.h)
    elaris_patch_ladybird(disable-reporting
        Libraries/LibWebView/ReportSubmission.cpp
        Libraries/LibWebView/Settings.h)
    # Reports name the Elaris version that sent them.
    file(STRINGS "${ELARIS_BRIDGE_DIR}/../Cargo.toml" elaris_version_line REGEX "^version = " LIMIT_COUNT 1)
    string(REGEX REPLACE "^version = \"([^\"]+)\".*" "\\1" elaris_version "${elaris_version_line}")
    target_compile_definitions(LibWebView PRIVATE "ELARIS_APPLICATION_VERSION=\"${elaris_version}\"")
    target_include_directories(LibWebView PRIVATE "${ELARIS_BRIDGE_DIR}/src")
    elaris_patch_ladybird(private-request-servers
        Libraries/LibWebView/Application.cpp
        Libraries/LibWebView/RequestServerManager.cpp
        Libraries/LibWebView/RequestServerManager.h
        Libraries/LibWebView/Application.h
        Libraries/LibWebView/CanonicalNavigable.cpp
        Libraries/LibWebView/CanonicalTraversable.cpp
        Libraries/LibWebView/BrowsingSession.cpp
        Libraries/LibWebView/BrowsingSession.h
        Libraries/LibWebView/FileDownloader.cpp
        Libraries/LibWebView/FileDownloader.h
        THEN renderer-session persistent-session session-permissions session-downloader session-policies extension-registry)
    elaris_patch_ladybird_ipc(accessibility-text-selection-ipc Services/WebContent/WebContentServer.ipc)
    elaris_patch_ladybird(accessibility-text-selection
        Services/WebContent/ConnectionFromClient.cpp
        Services/WebContent/ConnectionFromClient.h)
    if(TARGET harfbuzz AND ELARIS_VCPKG_PREFIX)
        # The installed vcpkg config incorrectly publishes `//include/harfbuzz`.
        set_property(TARGET harfbuzz PROPERTY INTERFACE_INCLUDE_DIRECTORIES
            "${ELARIS_VCPKG_PREFIX}/include/harfbuzz")
    endif()

    if(ELARIS_VCPKG_PREFIX)
        foreach(helper IN LISTS ladybird_helper_processes)
            if(TARGET ${helper})
                target_link_options(${helper} PRIVATE
                    "-Wl,-rpath,${CMAKE_BINARY_DIR}/lib"
                    "-Wl,-rpath,${ELARIS_VCPKG_PREFIX}/lib")
            endif()
        endforeach()
    endif()

    get_target_property(patched_headers LibWebView ELARIS_PATCHED_INCLUDE_DIRS)
    get_target_property(patched_common_headers LibWebCommon ELARIS_PATCHED_INCLUDE_DIRS)
    list(APPEND patched_headers ${patched_common_headers})

    function(elaris_add_bridge target)
        add_library(${target} SHARED
            "${ELARIS_BRIDGE_DIR}/src/bridge.cpp"
            "${ELARIS_BRIDGE_DIR}/src/passkey/passkey_prompter.cpp")
        if(TARGET ladybird_build_resource_files)
            # Ladybird's UI target stages the pages, templates, PDF.js viewer and fonts that the helper processes load. Build
            # that step with the bridge, so a clean build has the resources it needs.
            add_dependencies(${target} ladybird_build_resource_files)
        endif()
        if(APPLE)
            set(objc_sources
                "${ELARIS_BRIDGE_DIR}/src/resize_macos.mm"
                "${ELARIS_BRIDGE_DIR}/src/notification_backend_macos.mm"
                "${ELARIS_BRIDGE_DIR}/src/external_url_handler_macos.mm"
                "${ELARIS_BRIDGE_DIR}/src/spell_checker_macos.mm"
                "${ELARIS_BRIDGE_DIR}/src/frame_blitter_macos.mm"
                "${ELARIS_BRIDGE_DIR}/src/picture_in_picture_macos.mm"
                "${ELARIS_BRIDGE_DIR}/src/media_controls_macos.mm"
                "${LADYBIRD_SOURCE_DIR}/UI/Qt/CaptureAuthorizerMacOS.mm")
            # Ladybird's macOS translator reaches Apple's Translation framework through its Swift library, which Ladybird's
            # UI builds only with Swift and a recent enough SDK. Without it, pages are not offered translation.
            if(TARGET ladybird_translation_service)
                list(APPEND objc_sources
                    "${LADYBIRD_SOURCE_DIR}/UI/Qt/TranslatorMac.mm"
                    "${LADYBIRD_SOURCE_DIR}/UI/Qt/Conversions.mm")
                target_link_libraries(${target} PRIVATE ladybird_translation_service "-framework NaturalLanguage")
                target_link_options(${target} PRIVATE "LINKER:-weak_framework,Translation")
                target_compile_definitions(${target} PRIVATE ELARIS_HAS_TRANSLATOR)
            endif()
            target_sources(${target} PRIVATE ${objc_sources})
            set_source_files_properties(${objc_sources} PROPERTIES COMPILE_FLAGS "-fobjc-arc")
            target_link_libraries(${target} PRIVATE
                "-framework AVFoundation" "-framework CoreServices" "-framework UserNotifications" "-framework Cocoa"
                "-framework MediaPlayer" "-framework QuartzCore" "-framework Metal" "-framework IOSurface")
        elseif(LINUX)
            find_package(PkgConfig REQUIRED)
            pkg_check_modules(ELARIS_GIO REQUIRED IMPORTED_TARGET gio-2.0)
            target_sources(${target} PRIVATE "${ELARIS_BRIDGE_DIR}/src/external_url_handler_linux.cpp")
            target_link_libraries(${target} PRIVATE PkgConfig::ELARIS_GIO)
            # The GPU the window system presents on, for the Compositor to paint on.
            if(USE_VULKAN_DMABUF_IMAGES)
                target_sources(${target} PRIVATE "${ELARIS_BRIDGE_DIR}/src/presentation_gpu_linux.cpp")
                target_link_libraries(${target} PRIVATE Vulkan::Vulkan)
            endif()
        endif()
        target_compile_features(${target} PRIVATE cxx_std_20)
        target_include_directories(${target} PUBLIC "${ELARIS_BRIDGE_DIR}/include")
        target_compile_definitions(${target} PRIVATE
            "ELARIS_LADYBIRD_HELPER_DIR=\"$<TARGET_FILE_DIR:WebContent>\"")
        if(ELARIS_VCPKG_PREFIX)
            set_property(TARGET ${target} APPEND PROPERTY BUILD_RPATH "${ELARIS_VCPKG_PREFIX}/lib")
            target_link_options(${target} PRIVATE "-Wl,-rpath,${ELARIS_VCPKG_PREFIX}/lib")
        endif()
        target_include_directories(${target} SYSTEM BEFORE PRIVATE ${patched_headers})
        target_include_directories(${target} SYSTEM PRIVATE
            "${LADYBIRD_SOURCE_DIR}"
            "${LADYBIRD_SOURCE_DIR}/Libraries"
            "${LADYBIRD_SOURCE_DIR}/Services"
            "${CMAKE_BINARY_DIR}"
            "${CMAKE_BINARY_DIR}/Libraries"
            "${CMAKE_BINARY_DIR}/Services"
        )
        target_link_libraries(${target} PRIVATE AK LibGamepad LibRequests LibWebView LibWebCommon LibCore LibFileSystem LibGfx LibHTTP LibIPC LibURL LibUnicode)

        if(CMAKE_CXX_COMPILER_ID MATCHES "Clang|GNU")
            target_compile_options(${target} PRIVATE -Wall -Wextra -Wpedantic)
        endif()
        if(CMAKE_CXX_COMPILER_ID MATCHES "Clang")
            # Ladybird's application declaration macro expands AK::TRY's GNU statement expression.
            target_compile_options(${target} PRIVATE -Wno-gnu-statement-expression-from-macro-expansion)
        endif()
    endfunction()

    elaris_add_bridge(elaris_ladybird)

    if(ELARIS_BUILD_SMOKE_TESTS)
        if(APPLE)
            add_executable(elaris_resize_test
                "${ELARIS_BRIDGE_DIR}/tests/resize_macos.mm"
                "${ELARIS_BRIDGE_DIR}/src/resize_macos.mm")
            target_include_directories(elaris_resize_test PRIVATE "${ELARIS_BRIDGE_DIR}/include")
            target_link_libraries(elaris_resize_test PRIVATE "-framework Foundation" "-framework QuartzCore")
            set_target_properties(elaris_resize_test PROPERTIES OBJCXX_STANDARD 20)
            add_test(NAME elaris_resize_test COMMAND elaris_resize_test)
            set_tests_properties(elaris_resize_test PROPERTIES SKIP_RETURN_CODE 77 TIMEOUT 5)
        endif()
        add_executable(elaris_snapshot_test "${ELARIS_BRIDGE_DIR}/tests/snapshot.cpp")
        target_compile_features(elaris_snapshot_test PRIVATE cxx_std_20)
        add_test(NAME elaris_snapshot_test COMMAND elaris_snapshot_test)
        # Keep test-only identity creation and child termination out of runtime artifacts.
        elaris_add_bridge(elaris_session_probes)
        set_target_properties(elaris_session_probes PROPERTIES
            EXCLUDE_FROM_ALL TRUE LIBRARY_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/probes")
        target_compile_definitions(elaris_session_probes PRIVATE ELARIS_BUILD_SMOKE_TESTS)
        find_package(SQLite3 REQUIRED)
        if(TARGET SQLite3::SQLite3)
            target_link_libraries(elaris_session_probes PRIVATE SQLite3::SQLite3)
        else()
            target_link_libraries(elaris_session_probes PRIVATE SQLite::SQLite3)
        endif()
        # The shipped library carries no test-only exports.
        add_test(NAME elaris_ladybird_admission COMMAND "${CMAKE_NM}" -g $<TARGET_FILE:elaris_ladybird>)
        set_tests_properties(elaris_ladybird_admission PROPERTIES
            PASS_REGULAR_EXPRESSION "elaris_ladybird_open_session_at"
            FAIL_REGULAR_EXPRESSION "elaris_ladybird_test_")
        add_executable(elaris_ladybird_smoke "${ELARIS_BRIDGE_DIR}/tests/smoke.cpp")
        target_compile_features(elaris_ladybird_smoke PRIVATE cxx_std_20)
        target_link_libraries(elaris_ladybird_smoke PRIVATE elaris_session_probes)
        if(ELARIS_VCPKG_PREFIX)
            set_property(TARGET elaris_ladybird_smoke APPEND PROPERTY BUILD_RPATH "${ELARIS_VCPKG_PREFIX}/lib")
            target_link_options(elaris_ladybird_smoke PRIVATE "-Wl,-rpath,${ELARIS_VCPKG_PREFIX}/lib")
        endif()
        add_test(NAME elaris_ladybird_smoke
            COMMAND elaris_ladybird_smoke
                "${LADYBIRD_SOURCE_DIR}/Base/res"
                "${CMAKE_BINARY_DIR}/elaris-smoke-profile"
                "${ELARIS_BRIDGE_DIR}/tests/smoke.html"
        )
        add_test(NAME elaris_ladybird_form_pickers
            COMMAND elaris_ladybird_smoke
                "${LADYBIRD_SOURCE_DIR}/Base/res"
                "${CMAKE_BINARY_DIR}/elaris-picker-smoke-profile"
                "${ELARIS_BRIDGE_DIR}/tests/smoke.html"
                --form-pickers
        )
        if(APPLE)
            set_tests_properties(elaris_ladybird_smoke elaris_ladybird_form_pickers PROPERTIES
                ENVIRONMENT "DYLD_LIBRARY_PATH=${CMAKE_BINARY_DIR}/lib:${ELARIS_VCPKG_PREFIX}/lib")
        elseif(UNIX)
            set_tests_properties(elaris_ladybird_smoke elaris_ladybird_form_pickers PROPERTIES
                ENVIRONMENT "LD_LIBRARY_PATH=${CMAKE_BINARY_DIR}/lib:${ELARIS_VCPKG_PREFIX}/lib")
        endif()

        add_executable(elaris_ladybird_download_smoke "${ELARIS_BRIDGE_DIR}/tests/download_smoke.cpp")
        target_compile_features(elaris_ladybird_download_smoke PRIVATE cxx_std_20)
        target_link_libraries(elaris_ladybird_download_smoke PRIVATE elaris_session_probes)
        if(ELARIS_VCPKG_PREFIX)
            set_property(TARGET elaris_ladybird_download_smoke APPEND PROPERTY BUILD_RPATH "${ELARIS_VCPKG_PREFIX}/lib")
            target_link_options(elaris_ladybird_download_smoke PRIVATE "-Wl,-rpath,${ELARIS_VCPKG_PREFIX}/lib")
        endif()
        find_package(Python3 3.10 REQUIRED COMPONENTS Interpreter)
        add_test(NAME elaris_ladybird_session_tls
            COMMAND "${Python3_EXECUTABLE}" "${ELARIS_BRIDGE_DIR}/tests/session_tls.py"
                $<TARGET_FILE:elaris_ladybird_download_smoke> "${LADYBIRD_SOURCE_DIR}/Base/res")
        add_test(NAME elaris_ladybird_download_smoke
            COMMAND elaris_ladybird_download_smoke
                "${LADYBIRD_SOURCE_DIR}/Base/res"
                "${CMAKE_BINARY_DIR}/elaris-download-smoke"
        )
        if(APPLE)
            # The aggregate smoke launches a fresh engine for each persistent-session and worker phase.
            # Allow for macOS helper startup and idle worker shutdown without changing operation deadlines.
            set_tests_properties(elaris_ladybird_download_smoke PROPERTIES TIMEOUT 360)
            set_tests_properties(elaris_ladybird_download_smoke elaris_ladybird_session_tls PROPERTIES
                ENVIRONMENT "DYLD_LIBRARY_PATH=${CMAKE_BINARY_DIR}/lib:${ELARIS_VCPKG_PREFIX}/lib")
        elseif(UNIX)
            set_tests_properties(elaris_ladybird_download_smoke elaris_ladybird_session_tls PROPERTIES
                ENVIRONMENT "LD_LIBRARY_PATH=${CMAKE_BINARY_DIR}/lib:${ELARIS_VCPKG_PREFIX}/lib")
        endif()

        if(APPLE)
            add_executable(elaris_ladybird_picture_in_picture "${ELARIS_BRIDGE_DIR}/tests/picture_in_picture.cpp")
            target_compile_features(elaris_ladybird_picture_in_picture PRIVATE cxx_std_20)
            target_link_libraries(elaris_ladybird_picture_in_picture PRIVATE elaris_ladybird)
            if(ELARIS_VCPKG_PREFIX)
                set_property(TARGET elaris_ladybird_picture_in_picture APPEND PROPERTY BUILD_RPATH "${ELARIS_VCPKG_PREFIX}/lib")
                target_link_options(elaris_ladybird_picture_in_picture PRIVATE "-Wl,-rpath,${ELARIS_VCPKG_PREFIX}/lib")
            endif()
            add_test(NAME elaris_ladybird_picture_in_picture
                COMMAND elaris_ladybird_picture_in_picture
                    "${LADYBIRD_SOURCE_DIR}/Base/res"
                    "${CMAKE_BINARY_DIR}/elaris-picture-in-picture-profile"
                    "${ELARIS_BRIDGE_DIR}/tests/picture_in_picture.html"
                    "${LADYBIRD_SOURCE_DIR}/Tests/LibMedia/vp9_in_webm.webm"
            )
            set_tests_properties(elaris_ladybird_picture_in_picture PROPERTIES
                ENVIRONMENT "DYLD_LIBRARY_PATH=${CMAKE_BINARY_DIR}/lib:${ELARIS_VCPKG_PREFIX}/lib")
        endif()

        add_executable(elaris_ladybird_passkey_prompter
            "${ELARIS_BRIDGE_DIR}/tests/passkey_prompter.cpp"
            "${ELARIS_BRIDGE_DIR}/src/passkey/passkey_prompter.cpp")
        target_compile_features(elaris_ladybird_passkey_prompter PRIVATE cxx_std_20)
        target_include_directories(elaris_ladybird_passkey_prompter SYSTEM BEFORE PRIVATE ${patched_headers})
        target_include_directories(elaris_ladybird_passkey_prompter SYSTEM PRIVATE
            "${LADYBIRD_SOURCE_DIR}" "${LADYBIRD_SOURCE_DIR}/Libraries" "${LADYBIRD_SOURCE_DIR}/Services"
            "${CMAKE_BINARY_DIR}" "${CMAKE_BINARY_DIR}/Libraries" "${CMAKE_BINARY_DIR}/Services")
        target_link_libraries(elaris_ladybird_passkey_prompter PRIVATE elaris_ladybird AK LibWebView LibWebCommon LibCore LibURL)
        if(ELARIS_VCPKG_PREFIX)
            set_property(TARGET elaris_ladybird_passkey_prompter APPEND PROPERTY BUILD_RPATH "${ELARIS_VCPKG_PREFIX}/lib")
            target_link_options(elaris_ladybird_passkey_prompter PRIVATE "-Wl,-rpath,${ELARIS_VCPKG_PREFIX}/lib")
        endif()
        add_test(NAME elaris_ladybird_passkey_prompter
            COMMAND elaris_ladybird_passkey_prompter
                "${LADYBIRD_SOURCE_DIR}/Base/res"
                "${CMAKE_BINARY_DIR}/elaris-passkey-prompter-profile"
        )
        if(APPLE)
            set_tests_properties(elaris_ladybird_passkey_prompter PROPERTIES
                ENVIRONMENT "DYLD_LIBRARY_PATH=${CMAKE_BINARY_DIR}/lib:${ELARIS_VCPKG_PREFIX}/lib")
        elseif(UNIX)
            set_tests_properties(elaris_ladybird_passkey_prompter PROPERTIES
                ENVIRONMENT "LD_LIBRARY_PATH=${CMAKE_BINARY_DIR}/lib:${ELARIS_VCPKG_PREFIX}/lib")
        endif()

        add_executable(elaris_ladybird_engine_features "${ELARIS_BRIDGE_DIR}/tests/engine_features.cpp")
        target_compile_features(elaris_ladybird_engine_features PRIVATE cxx_std_20)
        target_link_libraries(elaris_ladybird_engine_features PRIVATE elaris_ladybird AK LibWebView LibWebCommon LibURL)
        if(ELARIS_VCPKG_PREFIX)
            set_property(TARGET elaris_ladybird_engine_features APPEND PROPERTY BUILD_RPATH "${ELARIS_VCPKG_PREFIX}/lib")
            target_link_options(elaris_ladybird_engine_features PRIVATE "-Wl,-rpath,${ELARIS_VCPKG_PREFIX}/lib")
        endif()
        set(extension_fixture "${CMAKE_BINARY_DIR}/elaris-fixture.xpi")
        add_custom_command(TARGET elaris_ladybird_engine_features POST_BUILD
            COMMAND "${CMAKE_COMMAND}" -E tar cf "${extension_fixture}" --format=zip manifest.json popup.html popup.js frame.html frame.js inner.html inner.js icon.png
            WORKING_DIRECTORY "${ELARIS_BRIDGE_DIR}/tests/extension")
        add_test(NAME elaris_ladybird_engine_features
            COMMAND elaris_ladybird_engine_features
                "${LADYBIRD_SOURCE_DIR}/Base/res"
                "${CMAKE_BINARY_DIR}/elaris-engine-features-profile"
                "${ELARIS_BRIDGE_DIR}/tests/sample.pdf"
                "${extension_fixture}"
        )
        if(APPLE)
            set_tests_properties(elaris_ladybird_engine_features PROPERTIES
                ENVIRONMENT "DYLD_LIBRARY_PATH=${CMAKE_BINARY_DIR}/lib:${ELARIS_VCPKG_PREFIX}/lib")
        elseif(UNIX)
            set_tests_properties(elaris_ladybird_engine_features PROPERTIES
                ENVIRONMENT "LD_LIBRARY_PATH=${CMAKE_BINARY_DIR}/lib:${ELARIS_VCPKG_PREFIX}/lib")
        endif()

    endif()

    # After every patch is applied, so every patched header directory is known.
    elaris_prefer_patched_headers()
endfunction()

cmake_language(DEFER DIRECTORY "${CMAKE_BINARY_DIR}" CALL elaris_add_ladybird_bridge)
