use super::{File, NODE, files_under, scratch, symlink, work};

const TYPESCRIPT_REPORT: &str = r#"{"covered": ["REQ-001"], "written": ["src/orders/package.json", "src/orders/index.ts", "src/index.ts", "test/orders.test.ts"]}"#;
const TYPESCRIPT_FAILED: &str = r#"{"checks": [{"name": "REQ-001 orders.get-id.return-order", "obligation": "REQ-001", "command": "npm test", "status": "failed", "output": "1 failing: an order is returned by its id"}]}"#;

// The three root files the node target's initialisation scaffolds, as the crate
// embeds them.
const NODE_SEED: [(&str, &str); 3] = [
    (".gitignore", include_str!("../../adapters/node/seed/.gitignore")),
    ("package.json", include_str!("../../adapters/node/seed/package.json")),
    ("tsconfig.json", include_str!("../../adapters/node/seed/tsconfig.json")),
];

// The three root files are scaffolded by the initialisation, before the
// build's turn, and the build writes the stem's directory and its entry line
// beside them, reporting none of the root.
#[tokio::test]
async fn node() {
    let written = [
        File::new("src/orders/package.json", "{ \"name\": \"@app/orders\" }\n"),
        File::new("src/orders/index.ts", "export function getOrder() {}\n"),
        File::new("src/index.ts", "export * as orders from \"./orders/index.ts\";\n"),
        File::new("test/orders.test.ts", "import { test } from \"node:test\";\n"),
    ];
    let project = NODE.built(&work(), &written, &[], TYPESCRIPT_REPORT).await;

    for (path, content) in NODE_SEED {
        assert_eq!(
            project.read(path).as_deref(),
            Some(content.as_bytes()),
            "the tree holds `{path}` as the initialisation scaffolded it"
        );
    }
    assert_eq!(
        project.read("src/index.ts").as_deref(),
        Some("export * as orders from \"./orders/index.ts\";\n".as_bytes()),
        "the entry holds the stem's one line"
    );
}

// The initialisation scaffolds each root file the tree lacks and nothing over
// what it holds: a held manifest stands as it is, a link at a root path is
// left standing, and a tree initialised once is changed by nothing after.
#[tokio::test]
async fn init() {
    let project = scratch();
    project.write("package.json", "{ \"name\": \"held\" }\n");
    symlink("../outside", project.path().join(".gitignore")).expect("planting the link");

    NODE.init(&project).await.expect("init over the held tree");

    assert_eq!(
        project.read("tsconfig.json").as_deref(),
        Some(NODE_SEED[2].1.as_bytes()),
        "the file the tree lacked is scaffolded as the crate embeds it"
    );
    assert_eq!(
        project.read("package.json").as_deref(),
        Some(b"{ \"name\": \"held\" }\n".as_slice()),
        "a held manifest stands"
    );
    assert_eq!(
        std::fs::read_link(project.path().join(".gitignore")).expect("the link stands").to_str(),
        Some("../outside"),
        "a link at a root path is left standing"
    );
    assert_eq!(
        files_under(project.path()),
        ["package.json", "tsconfig.json"].map(str::to_owned).into()
    );

    NODE.init(&project).await.expect("init over the initialised tree");
    assert_eq!(
        files_under(project.path()),
        ["package.json", "tsconfig.json"].map(str::to_owned).into()
    );
}

#[tokio::test]
async fn verify() {
    let project = scratch();
    project.write("package.json", "{}");
    NODE.failed(&project, &work(), TYPESCRIPT_FAILED).await;
}
