use emery_sdk::spec::{Requirement, Scenario};
use emery_sdk::target::Operation;
use omnia_test::host::{Scratch, ScriptedModel};

use super::{
    Edit, File, REACT_MUI, correction, edit_files, files_under, recorded_example, scratch, work,
    write_files,
};

const REPORT: &str = r#"{"covered": ["REQ-001"], "written": ["src/orders/index.ts", "src/orders/OrdersScreen.tsx", "src/index.ts", "test/orders.test.tsx", "README.md"]}"#;

// What the react-mui target's initialisation scaffolds, as the crate embeds it.
const SEED: [(&str, &str); 12] = [
    (".gitignore", include_str!("../../adapters/react-mui/seed/.gitignore")),
    ("index.html", include_str!("../../adapters/react-mui/seed/index.html")),
    ("package-lock.json", include_str!("../../adapters/react-mui/seed/package-lock.json")),
    ("package.json", include_str!("../../adapters/react-mui/seed/package.json")),
    ("src/main.tsx", include_str!("../../adapters/react-mui/seed/src/main.tsx")),
    ("src/shell/App.tsx", include_str!("../../adapters/react-mui/seed/src/shell/App.tsx")),
    ("src/shell/api.ts", include_str!("../../adapters/react-mui/seed/src/shell/api.ts")),
    ("src/shell/modules.ts", include_str!("../../adapters/react-mui/seed/src/shell/modules.ts")),
    ("test/render.tsx", include_str!("../../adapters/react-mui/seed/test/render.tsx")),
    ("test/setup.ts", include_str!("../../adapters/react-mui/seed/test/setup.ts")),
    ("tsconfig.json", include_str!("../../adapters/react-mui/seed/tsconfig.json")),
    ("vite.config.ts", include_str!("../../adapters/react-mui/seed/vite.config.ts")),
];

fn screen() -> [File; 5] {
    [
        File::new("src/orders/index.ts", "export const screens = [];\n"),
        File::new("src/orders/OrdersScreen.tsx", "export function OrdersScreen() {}\n"),
        File::new("src/index.ts", "export * as orders from \"./orders/index.ts\";\n"),
        File::new("test/orders.test.tsx", "import { test } from \"vitest\";\n"),
        File::new("README.md", "## Run\n\n    npm install --ignore-scripts\n    npm run dev\n"),
    ]
}

// The seed is scaffolded before the build's turn, and the build writes the
// stem's directory, its entry line, and the README beside it, reporting none
// of the seed.
#[tokio::test]
async fn react_mui() {
    let project = REACT_MUI.built(&work(), &screen(), &[], REPORT).await;

    for (path, content) in SEED {
        assert_eq!(
            project.read(path).as_deref(),
            Some(content.as_bytes()),
            "the tree holds `{path}` as the initialisation scaffolded it"
        );
    }
}

// The initialisation scaffolds each seeded file the tree lacks, creating its
// directory, and leaves a held file standing; a tree initialised once is
// changed by nothing after.
#[tokio::test]
async fn init() {
    let project = scratch();
    project.write("package.json", "{ \"name\": \"held\" }\n");

    REACT_MUI.init(&project).await.expect("init over the held tree");

    assert_eq!(
        project.read("package.json").as_deref(),
        Some(b"{ \"name\": \"held\" }\n".as_slice()),
        "a held manifest stands"
    );
    let seeded = SEED.map(|(path, _)| path.to_owned()).into();
    assert_eq!(files_under(project.path()), seeded, "every seeded file is in the tree");

    REACT_MUI.init(&project).await.expect("init over the initialised tree");
    assert_eq!(files_under(project.path()), seeded, "a second init adds nothing");
}

// A report over a tree a person cannot start, here one with no README, is
// refused with a correction naming what is missing, and the tree that adds
// it is accepted.
#[tokio::test]
async fn unstartable() {
    let project = scratch();
    REACT_MUI.init(&project).await.expect("init over the empty tree");
    let [index, view, entry, test, readme] = screen();
    let model = ScriptedModel::answering([REPORT, REPORT])
        .calling(0, [write_files(&[index, view, entry, test])])
        .calling(1, [write_files(&[readme])]);

    REACT_MUI.build(&project, &model).await.expect("the started tree is accepted");
    model.assert_exhausted();

    let correction = correction(&model);
    assert!(
        correction.contains("README.md: missing"),
        "the correction names the missing README: {correction}"
    );
}

// A shell the build broke, its entry no longer mounting the app, is refused
// the same way.
#[tokio::test]
async fn unmounted() {
    let project = scratch();
    REACT_MUI.init(&project).await.expect("init over the empty tree");
    let mounts = Edit::new("src/main.tsx", "createRoot(root)", "renderInto(root)");
    let restores = Edit::new("src/main.tsx", "renderInto(root)", "createRoot(root)");
    let model = ScriptedModel::answering([REPORT, REPORT])
        .calling(0, [write_files(screen()), edit_files(&[mounts])])
        .calling(1, [edit_files(&[restores])]);

    REACT_MUI.build(&project, &model).await.expect("the restored entry is accepted");
    model.assert_exhausted();

    let correction = correction(&model);
    assert!(
        correction.contains("src/main.tsx: does not hold `createRoot(`"),
        "the correction names the broken entry: {correction}"
    );
}

// A screen that leaves out what its opening scenario shows, here the search
// field and the navigation no step acts on, is refused with a correction
// naming each text, while a masked value and an unnamed control ask for
// nothing; the screen that adds them is accepted.
#[tokio::test]
async fn unshown() {
    let mut work = work();
    work.requirements[0].scenarios = vec![Scenario {
        id: "SCN-001".to_owned(),
        name: "Open the orders screen".to_owned(),
        given: vec!["the orders screen is not yet open".to_owned()],
        when: "the user opens the orders screen".to_owned(),
        then: vec![
            "the screen shows the heading \"Orders\" and the navigation \"Main\"".to_owned(),
            "the screen shows a textbox \"Search\", a button \"\", and a button \"{value}\""
                .to_owned(),
        ],
    }];
    let project = scratch();
    REACT_MUI.init(&project).await.expect("init over the empty tree");
    let [index, _, entry, _, readme] = screen();
    let titled = File::new(
        "test/orders.test.tsx",
        "test(\"REQ-001 SCN-001: the orders screen opens\", () => {});\n",
    );
    let bare = File::new(
        "src/orders/OrdersScreen.tsx",
        "export const OrdersScreen = () => <Typography>Orders</Typography>;\n",
    );
    let whole = Edit::new(
        "src/orders/OrdersScreen.tsx",
        "<Typography>Orders</Typography>",
        "<><List aria-label=\"Main\" /><Typography>Orders</Typography>\n  <TextField \
         label='Search' /></>",
    );
    let model = ScriptedModel::answering([REPORT, REPORT])
        .calling(0, [write_files(&[index, bare, entry, titled, readme])])
        .calling(1, [edit_files(&[whole])]);

    REACT_MUI.build_work(&project, &model, &work).await.expect("the whole screen is accepted");
    model.assert_exhausted();

    let correction = correction(&model);
    for text in ["\"Main\"", "\"Search\""] {
        assert!(
            correction.contains(&format!("scenario `SCN-001` shows {text}")),
            "the correction names {text}: {correction}"
        );
    }
    for text in ["\"Orders\"", "\"\"", "\"{value}\""] {
        assert!(
            !correction.contains(&format!("shows {text}")),
            "the correction asks nothing of {text}: {correction}"
        );
    }
}

// An added requirement with a recorded example: a model reads its scenario,
// and the replay its code does not run yet is reported skipped.
#[tokio::test]
async fn unreplayed_example() {
    let project = built_tree().await;
    let mut assignment = work().assignment();
    assignment.specification.contracts = vec![recorded_example("CON-002", "REQ-001")];
    assignment.operations.push(Operation::Add {
        id: "CON-002".to_owned(),
    });

    REACT_MUI.unreplayed(&project, assignment, "CON-002").await;
}

// A retired requirement whose control the tree still shows fails on the
// model's reading, which no code decision overrides.
#[tokio::test]
async fn retired_served() {
    let project = built_tree().await;
    let mut work = work();
    work.retired = vec![Requirement {
        id: "REQ-009".to_owned(),
        subject: "orders.export-csv".to_owned(),
        statement: "An operator can download their orders as CSV.".to_owned(),
        scenarios: Vec::new(),
    }];

    REACT_MUI.retired_served(&project, &work, "REQ-009").await;
}

// The initialised tree with the orders screen in it, as a build leaves it.
async fn built_tree() -> Scratch {
    let project = scratch();
    REACT_MUI.init(&project).await.expect("init over the empty tree");
    project.write("src/orders/OrdersScreen.tsx", "export function OrdersScreen() {}\n");
    project.write("README.md", "## Run\n\n    npm run dev\n");
    project
}
