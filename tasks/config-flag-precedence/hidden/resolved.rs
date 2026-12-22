const NO_ARGS: [&str; 0] = [];

const LAGOON: &str = "backend = lagoon\nendpoint = https://store.example.org:9000\n";
const GRANARY: &str = "endpoint = https://grain.example.org/up\nbackend = gr\n";
const HARBOR: &str = "backend = harbor\nendpoint = http://quay.example.org\n";

fn run(saved: &str, args: &[&str]) -> (Backend, String) {
    let run = resolve(saved, args).unwrap();
    (run.backend, run.endpoint)
}

fn at(backend: Backend, endpoint: &str) -> (Backend, String) {
    (backend, endpoint.to_string())
}

// The report: another backend by flag, a custom endpoint saved.

#[test]
fn another_backend_by_flag_uses_its_own_address() {
    assert_eq!(
        run(LAGOON, &["--backend", "harbor"]),
        at(Backend::Harbor, "https://put.harbor.example.org")
    );
    assert_eq!(
        run(LAGOON, &["--backend=granary"]),
        at(Backend::Granary, "https://granary.example.com/v2")
    );
    assert_eq!(
        run(GRANARY, &["--backend", "lg"]),
        at(Backend::Lagoon, "https://in.lagoon.example.net")
    );
    // Away from the backend that is also the default.
    assert_eq!(
        run(HARBOR, &["--backend", "lagoon"]),
        at(Backend::Lagoon, "https://in.lagoon.example.net")
    );
}

#[test]
fn another_backend_by_flag_keeps_the_other_saved_settings() {
    let saved = format!("{LAGOON}folder = photos/2026\nretries = 5\n");
    let run = resolve(&saved, &["--backend", "harbor", "a/cat.jpg"]).unwrap();
    assert_eq!(run.folder, "photos/2026");
    assert_eq!(run.retries, 5);
    assert_eq!(
        run.target(&run.files[0]),
        "https://put.harbor.example.org/photos/2026/cat.jpg"
    );
}

// The neighbouring cases, which work at the start and must go on working.

#[test]
fn saved_endpoint_is_used_for_the_saved_backend() {
    assert_eq!(
        run(LAGOON, &NO_ARGS),
        at(Backend::Lagoon, "https://store.example.org:9000")
    );
    assert_eq!(
        run(GRANARY, &NO_ARGS),
        at(Backend::Granary, "https://grain.example.org/up")
    );
    assert_eq!(
        run(HARBOR, &["--retries", "1"]),
        at(Backend::Harbor, "http://quay.example.org")
    );
}

#[test]
fn saved_endpoint_is_used_when_the_flag_names_the_same_backend() {
    assert_eq!(
        run(LAGOON, &["--backend", "lagoon"]),
        at(Backend::Lagoon, "https://store.example.org:9000")
    );
    // The same backend by its short name.
    assert_eq!(
        run(LAGOON, &["--backend=lg"]),
        at(Backend::Lagoon, "https://store.example.org:9000")
    );
    assert_eq!(
        run(HARBOR, &["--backend", "harbor"]),
        at(Backend::Harbor, "http://quay.example.org")
    );
}

#[test]
fn endpoint_flag_always_wins() {
    let mine = "https://box.example.org";
    let flag = ["--endpoint", mine];
    assert_eq!(run("", &flag), at(Backend::Harbor, mine));
    assert_eq!(run(LAGOON, &flag), at(Backend::Lagoon, mine));
    assert_eq!(
        run(LAGOON, &["--endpoint", mine, "--backend", "lagoon"]),
        at(Backend::Lagoon, mine)
    );
    assert_eq!(
        run(LAGOON, &["--endpoint", mine, "--backend", "harbor"]),
        at(Backend::Harbor, mine)
    );
}

#[test]
fn backend_flag_with_no_saved_endpoint_uses_the_built_in_one() {
    for saved in ["", "backend = harbor\n", "retries = 5\n"] {
        assert_eq!(
            run(saved, &["--backend", "granary"]),
            at(Backend::Granary, "https://granary.example.com/v2")
        );
    }
}
