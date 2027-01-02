use std::collections::BTreeSet;
use std::num::NonZeroU32;
use std::path::Path;
use std::{env, fs};

use super::{case, refused};
use crate::case::{CASES, carried_secret, check_tree, named_secret};

#[test]
fn case_schema() {
    let one = case("[[source]]\nadapter = \"python\"\nfixture = \"f\"\nstems = [\"a\"]\n\n[[requirement]]\nanchor = \"a.py#L1\"\ngloss = \"g\"\n")
            .expect("one source, the item's by default");
    assert_eq!(one.sources[0].name(), "python", "a source unnamed is named for its adapter");
    assert_eq!(one.source(None).unwrap().name(), "python");
    assert_eq!(one.sources[0].rank, None, "a source unranked leaves the rank to its kind");

    let ranked = case(
        "[[source]]\nname = \"docs\"\nadapter = \"documentation\"\nfixture = \"d\"\n\n\
             [[source]]\nname = \"faq\"\nadapter = \"documentation\"\nfixture = \"f\"\nrank = 4\n",
    )
    .expect("a ranked source");
    assert_eq!(ranked.sources[0].rank, None);
    assert_eq!(ranked.sources[1].rank, NonZeroU32::new(4));

    let zero = refused("[[source]]\nadapter = \"python\"\nfixture = \"f\"\nrank = 0\n");
    assert!(zero.contains("nonzero"), "zero is no rank, as the engine has it: {zero}");

    let several = refused(
        "[[source]]\nname = \"docs\"\nadapter = \"documentation\"\nfixture = \"d\"\n\n\
             [[source]]\nname = \"brief\"\nadapter = \"intent\"\ndescription = \"Ship it.\"\n\n\
             [[requirement]]\nanchor = \"a.md#L1\"\ngloss = \"g\"\n",
    );
    assert!(several.contains("names no source"), "an item of several sources names its own");

    let both = refused("[[source]]\nadapter = \"intent\"\nfixture = \"f\"\ndescription = \"d\"\n");
    assert!(both.contains("not both or neither"));

    let unknown = refused(
        "[[source]]\nadapter = \"python\"\nfixture = \"f\"\n\n[[behaviour]]\ngloss = \"g\"\nstatus = \"agreed\"\nclaims = [{ source = \"docs\", anchor = \"a.md#L1\" }]\n",
    );
    assert!(unknown.contains("names no source of the case: `docs`"));

    let status = refused(
        "[[source]]\nadapter = \"python\"\nfixture = \"f\"\n\n[[behaviour]]\ngloss = \"g\"\nstatus = \"settled\"\nclaims = [{ source = \"python\", anchor = \"a.py#L1\" }]\n",
    );
    assert!(status.contains("`settled`"));

    let two = "[[source]]\nname = \"docs\"\nadapter = \"documentation\"\nfixture = \"d\"\n\n\
                   [[source]]\nname = \"faq\"\nadapter = \"documentation\"\nfixture = \"f\"\n\n";
    let unlosing = refused(&format!(
        "{two}[[behaviour]]\ngloss = \"g\"\nstatus = \"agreed\"\nloser = \"faq\"\n\
             claims = [{{ source = \"docs\", anchor = \"a.md#L1\" }}, {{ source = \"faq\", anchor = \"b.md#L1\" }}]\n"
    ));
    assert!(unlosing.contains("under no disagreement"), "{unlosing}");
    let unstated = refused(&format!(
        "{two}[[behaviour]]\ngloss = \"g\"\nloser = \"faq\"\n\
             claims = [{{ source = \"docs\", anchor = \"a.md#L1\" }}, {{ source = \"faq\", anchor = \"b.md#L1\" }}]\n"
    ));
    assert!(unstated.contains("under no disagreement"), "{unstated}");
    let stranger = refused(&format!(
        "{two}[[behaviour]]\ngloss = \"g\"\nstatus = \"divergence\"\nloser = \"faq\"\n\
             claims = [{{ source = \"docs\", anchor = \"a.md#L1\" }}]\n"
    ));
    assert!(stranger.contains("none of its claims is from"), "{stranger}");
    case(&format!(
            "{two}[[behaviour]]\ngloss = \"g\"\nstatus = \"divergence\"\nloser = \"faq\"\n\
             claims = [{{ source = \"docs\", anchor = \"a.md#L1\" }}, {{ source = \"faq\", anchor = \"b.md#L1\" }}]\n"
        ))
        .expect("a loser among the claims' sources under a disagreement");

    let one = "[[source]]\nadapter = \"typescript\"\nfixture = \"f\"\n";
    let named = case(&format!("reference = \"evals/cases/train/reference\"\n{one}"))
        .expect("a reference relative to the root");
    assert_eq!(named.reference.as_deref(), Some("evals/cases/train/reference"));
    assert_eq!(case(one).unwrap().reference, None, "a case need name no reference");

    let absolute = refused(&format!("reference = \"/tmp/reference\"\n{one}"));
    assert!(absolute.contains("not a path relative to the repository root"), "{absolute}");
    let empty = refused(&format!("reference = \"\"\n{one}"));
    assert!(empty.contains("not a path relative"), "{empty}");
}

// Every committed case parses under the shape, with every item at a
// source of its case, and every committed fixture and reference tree
// passes the credential gate.
#[test]
fn committed_cases() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut seen = 0;
    let mut checked = BTreeSet::new();
    for entry in fs::read_dir(root.join(CASES)).unwrap() {
        let dir = entry.unwrap().path();
        let Ok(text) = fs::read_to_string(dir.join("expected.toml")) else { continue };
        let expected = case(&text).unwrap_or_else(|error| panic!("{}: {error}", dir.display()));
        for tree in expected.trees() {
            let path = root.join(tree);
            if path.is_dir() && checked.insert(tree.to_owned()) {
                check_tree(&path, tree)
                    .unwrap_or_else(|error| panic!("{}: {error}", dir.display()));
            }
        }
        seen += 1;
    }
    assert!(seen > 0, "the cases are beside the runner");
    check_tree(&root.join("examples"), "examples")
        .unwrap_or_else(|error| panic!("examples: {error}"));
}

#[test]
fn fixture_credentials() {
    assert_eq!(named_secret(".env"), Some("a file that carries a credential by name"));
    assert_eq!(
        named_secret("config/.env.production"),
        Some("a file that carries a credential by name")
    );
    assert_eq!(named_secret(".env.example"), None);
    assert_eq!(named_secret(".npmrc"), None);

    let nr_populated =
        br#"{"new_relic_license_key":{"all":"0123456789abcdef0123456789abcdef01234567"}}"#;
    assert_eq!(
        carried_secret("azure/parameters.json", nr_populated).as_deref(),
        Some("parameter `new_relic_license_key` carries a credential literal")
    );
    let nr_empty = br#"{"new_relic_license_key":{"all":"","vnet-prod":""},"key_vault_secret_name_confluent_key":{"all":"realtime-confluent-key"}}"#;
    assert_eq!(carried_secret("azure/parameters.json", nr_empty), None);

    let storage_key = format!("\"{}a+b/==\"", "A".repeat(82));
    assert_eq!(
        carried_secret("config.json", storage_key.as_bytes()).as_deref(),
        Some("an Azure Storage account key")
    );
    let lockfile_hash = format!("\"integrity\": \"sha512-{}a+b/==\"", "A".repeat(82));
    assert_eq!(carried_secret("package-lock.json", lockfile_hash.as_bytes()), None);
}

// A stem is staged into `emery.toml` as the operator wrote it, whatever it
// holds.
#[test]
fn plan_order() {
    let expected = case(
        "[plan]\nbudget = 3\norder = [\"a\\\"b\", \"c\\\\d\"]\n\n\
         [[source]]\nadapter = \"intent\"\ndescription = \"d\"\n",
    )
    .unwrap();
    let staged: toml::Table = toml::from_str(&expected.plan.unwrap().table()).unwrap();
    assert_eq!(staged["plan"]["order"], toml::Value::from(vec!["a\"b", "c\\d"]));
}
