use super::*;

struct TemporaryTree(PathBuf);

impl TemporaryTree {
    fn new() -> Self {
        let counter = SESSION_COUNTER.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "cosmos-procedures-process-{}-{counter}",
            std::process::id()
        ));
        fs::create_dir_all(&root).expect("temporary test tree should be created");
        Self(root)
    }

    fn root(&self) -> &Path {
        &self.0
    }
}

impl Drop for TemporaryTree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn test_config(tree: &TemporaryTree) -> BridgeConfig {
    let project_root = tree.root().join("project");
    let application_root = tree.root().join("application");
    fs::create_dir_all(project_root.join("lib")).expect("project library directory");
    fs::create_dir_all(project_root.join("data")).expect("project data directory");
    fs::create_dir_all(&application_root).expect("application directory");
    fs::write(application_root.join("ruby"), b"test runtime").expect("runtime placeholder");
    fs::write(application_root.join("bridge.rb"), b"# bridge placeholder")
        .expect("service placeholder");
    fs::write(project_root.join("lib").join("approved.rb"), b"# approved")
        .expect("approved library placeholder");

    BridgeConfig {
        ruby_executable: application_root.join("ruby"),
        service_entrypoint: application_root.join("bridge.rb"),
        required_runtime: RubyRuntimeVersion { major: 2, minor: 5 },
        project_root,
        allowed_libraries: vec![tree.root().join("project").join("lib").join("approved.rb")],
        read_roots: vec![tree.root().join("project").join("data")],
        write_roots: Vec::new(),
        environment: BTreeMap::new(),
        runtime_probe_timeout: Duration::from_secs(1),
        startup_timeout: Duration::from_secs(1),
        io_timeout: Duration::from_secs(1),
        shutdown_timeout: Duration::from_secs(1),
    }
}

#[test]
fn disabled_supervisor_does_not_probe_or_spawn_ruby() {
    let mut supervisor = RubyCompatSupervisor::new(None);

    assert!(!supervisor.start().expect("disabled start should succeed"));
    assert!(!supervisor.is_running());
    assert!(!supervisor
        .shutdown()
        .expect("disabled shutdown should succeed"));
}

#[test]
fn validates_paths_and_builds_project_relative_session_policy() {
    let tree = TemporaryTree::new();
    let config = test_config(&tree);

    let validated = config.validate().expect("fixture policy should be valid");

    assert_eq!(validated.session_policy.project_root, ".");
    assert_eq!(
        validated.session_policy.allowed_libraries,
        vec!["lib/approved.rb"]
    );
    assert_eq!(validated.session_policy.read_roots, vec!["data"]);
    assert!(validated.session_policy.write_roots.is_empty());
}

#[test]
fn rejects_library_paths_outside_the_project_root() {
    let tree = TemporaryTree::new();
    let mut config = test_config(&tree);
    let outside_library = tree.root().join("outside.rb");
    fs::write(&outside_library, b"# outside").expect("outside library placeholder");
    config.allowed_libraries.push(outside_library);

    let error = config
        .validate()
        .expect_err("outside path should be denied");

    assert!(matches!(
        error,
        BridgeProcessError::InvalidConfiguration(message)
            if message.contains("escapes the project root")
    ));
}

#[test]
fn rejects_ruby_code_injection_environment_variables() {
    let tree = TemporaryTree::new();
    let mut config = test_config(&tree);
    config
        .environment
        .insert("RUBYOPT".to_owned(), "-rmalicious".to_owned());

    let error = config.validate().expect_err("RUBYOPT should be rejected");

    assert!(matches!(
        error,
        BridgeProcessError::InvalidConfiguration(message)
            if message.contains("RUBYOPT")
    ));
}

#[test]
fn parses_pinned_ruby_version_output() {
    assert_eq!(
        parse_runtime_version("ruby 2.5.9p229 (2019-10-01 revision 67812) [x64-mingw32]"),
        Some(RubyRuntimeVersion { major: 2, minor: 5 })
    );
    assert_eq!(parse_runtime_version("not ruby"), None);
    assert_eq!(parse_runtime_version("python 2.5.9"), None);
    assert_eq!(
        parse_reported_runtime_version("2.5.9p229"),
        Some(RubyRuntimeVersion { major: 2, minor: 5 })
    );
}

#[test]
fn rejects_empty_and_oversized_frames_before_reading_body() {
    let empty = 0_u32.to_be_bytes();
    assert!(matches!(
        read_frame(&mut io::Cursor::new(empty)),
        Err(BridgeProcessError::Protocol(message))
            if message.contains("invalid size 0")
    ));

    let too_large = ((ipc::MAX_FRAME_SIZE_BYTES + 1) as u32).to_be_bytes();
    assert!(matches!(
        read_frame(&mut io::Cursor::new(too_large)),
        Err(BridgeProcessError::Protocol(message))
            if message.contains("invalid size")
    ));
}

#[test]
fn encoded_frames_use_big_endian_length_prefix() {
    let frame = BridgeFrame::HostHello(HandshakeRequest {
        session_id: "session-1".to_owned(),
        supported_protocol_versions: vec![ipc::IPC_PROTOCOL_VERSION],
        host_version: "test".to_owned(),
    });
    let encoded = encode_frame(&frame).expect("frame should encode");
    let body_length = u32::from_be_bytes(encoded[..4].try_into().expect("four-byte prefix"));

    assert_eq!(body_length as usize, encoded.len() - 4);
    assert_eq!(
        read_frame(&mut io::Cursor::new(encoded)).expect("frame should read"),
        Some(frame)
    );
}

#[test]
fn outgoing_frames_cannot_exceed_the_protocol_limit() {
    let frame = BridgeFrame::HostHello(HandshakeRequest {
        session_id: "session-1".to_owned(),
        supported_protocol_versions: vec![ipc::IPC_PROTOCOL_VERSION],
        host_version: "x".repeat(ipc::MAX_FRAME_SIZE_BYTES),
    });

    assert!(matches!(
        encode_frame(&frame),
        Err(BridgeProcessError::Protocol(message))
            if message.contains("invalid size")
    ));
}
