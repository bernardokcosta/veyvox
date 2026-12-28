//! Holds the permission rules to answers that the ones of the client give too.
//!
//! The same file is checked in `packages/web/src/utils/permissions.parity.test.ts`.

#![expect(
    clippy::expect_used,
    reason = "clippy only exempts functions marked as tests, and these helpers read a fixture"
)]
#![expect(
    clippy::struct_excessive_bools,
    reason = "a case lists independent answers"
)]

use std::{collections::HashMap, sync::LazyLock};

use serde::Deserialize;
use veyvox_domain::ids::{RoleId, SpaceId, UserId};
use veyvox_domain::permissions::{
    AssignedRole, Authority, ChannelOverrides, HeldBitsRefusal, HierarchyStanding, OverrideRow,
    OverrideRule, OverrideTarget, Permissions, ScopeOverrides, Subject, check_override_change,
    check_role_change, override_set_version, override_version, resolve, role_version,
};

static FIXTURE: LazyLock<Fixture> = LazyLock::new(|| {
    serde_json::from_str(include_str!("fixtures/permissions.json")).expect("a readable fixture")
});

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Fixture {
    space_id: String,
    user_id: String,
    permissions: Vec<NamedBit>,
    stored: Vec<StoredCase>,
    wire: Vec<WireCase>,
    allows: Vec<AllowsCase>,
    resolution: Vec<ResolutionCase>,
    hierarchy: Vec<HierarchyCase>,
    role_change: Vec<ChangeCase<String>>,
    override_change: Vec<ChangeCase<Option<Rule>>>,
    role_version: Vec<RoleVersionCase>,
    override_version: Vec<OverrideVersionCase>,
    override_set: Vec<OverrideSetCase>,
}

#[derive(Debug, Deserialize)]
struct NamedBit {
    name: String,
    bit: String,
}

#[derive(Debug, Deserialize)]
struct StoredCase {
    value: String,
    canonical: String,
}

#[derive(Debug, Deserialize)]
struct WireCase {
    value: String,
    valid: bool,
}

#[derive(Debug, Deserialize)]
struct AllowsCase {
    held: String,
    required: String,
    result: bool,
}

#[derive(Debug, Deserialize)]
struct Role {
    id: String,
    permissions: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Rule {
    allow: String,
    deny: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    target_type: String,
    target_id: String,
    #[serde(flatten)]
    rule: Rule,
}

#[derive(Debug, Deserialize)]
struct ResolutionCase {
    subject: String,
    roles: Vec<Role>,
    everyone: String,
    category: Option<Vec<Row>>,
    channel: Option<Vec<Row>>,
    result: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Standing {
    authority: String,
    top_position: i64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HierarchyCase {
    actor: Standing,
    target: Standing,
    position: i64,
    act: bool,
    edit_own_roles: bool,
    edit_roles: bool,
    manage_role: bool,
}

#[derive(Debug, Deserialize)]
struct ChangeCase<T> {
    held: String,
    before: T,
    after: T,
    refusal: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RoleVersionCase {
    permissions: String,
    version: String,
}

#[derive(Debug, Deserialize)]
struct OverrideVersionCase {
    row: Option<Rule>,
    version: String,
}

#[derive(Debug, Deserialize)]
struct OverrideSetCase {
    channel: Vec<Row>,
    category: Vec<Row>,
    hidden: bool,
    follows: bool,
    version: String,
}

fn id(value: &str) -> u64 {
    value.parse().expect("a numeric id in the fixture")
}

fn space_id() -> SpaceId {
    SpaceId::new(id(&FIXTURE.space_id))
}

fn bits(value: &str) -> Permissions {
    Permissions::parse_wire(value).expect("a canonical value in the fixture")
}

fn rule(rule: &Rule) -> OverrideRule {
    OverrideRule {
        allow: bits(&rule.allow),
        deny: bits(&rule.deny),
    }
}

fn scope(rows: &[Row]) -> ScopeOverrides {
    rows.iter()
        .map(|row| OverrideRow {
            target: OverrideTarget::from_stored(&row.target_type, id(&row.target_id))
                .expect("a known kind of target in the fixture"),
            rule: rule(&row.rule),
        })
        .collect()
}

fn standing(standing: &Standing) -> HierarchyStanding {
    HierarchyStanding {
        authority: match standing.authority.as_str() {
            "owner" => Authority::Owner,
            "admin" => Authority::InstanceAdmin,
            _ => Authority::Member,
        },
        top_position: standing.top_position,
    }
}

fn code(result: Result<(), HeldBitsRefusal>) -> Option<&'static str> {
    result.err().map(HeldBitsRefusal::code)
}

#[test]
fn both_define_the_same_permissions() {
    let expected: HashMap<_, _> = FIXTURE
        .permissions
        .iter()
        .map(|permission| (permission.name.as_str(), bits(&permission.bit)))
        .collect();
    let actual: HashMap<_, _> = Permissions::all().iter_names().collect();

    assert_eq!(actual, expected);
}

#[test]
fn from_stored_reads_every_old_form_alike() {
    for case in &FIXTURE.stored {
        assert_eq!(
            Permissions::from_stored(&case.value).to_string(),
            case.canonical,
            "{case:?}"
        );
    }
}

#[test]
fn parse_wire_accepts_the_same_values() {
    for case in &FIXTURE.wire {
        assert_eq!(
            Permissions::parse_wire(&case.value).is_ok(),
            case.valid,
            "{case:?}"
        );
    }
}

#[test]
fn allows_gives_the_same_answers() {
    for case in &FIXTURE.allows {
        assert_eq!(
            bits(&case.held).allows(bits(&case.required)),
            case.result,
            "{case:?}"
        );
    }
}

#[test]
fn resolve_gives_the_same_permissions() {
    for case in &FIXTURE.resolution {
        let roles: Vec<_> = case
            .roles
            .iter()
            .map(|role| AssignedRole {
                id: RoleId::new(id(&role.id)),
                permissions: role.permissions.as_deref().map(bits),
            })
            .collect();
        let subject = match case.subject.as_str() {
            "owner" => Subject::Owner,
            "admin" => Subject::InstanceAdmin,
            "outsider" => Subject::Outsider,
            _ => Subject::Member {
                user_id: UserId::new(id(&FIXTURE.user_id)),
                roles: &roles,
            },
        };
        let overrides = case.channel.as_deref().map(|channel| ChannelOverrides {
            category: case.category.as_deref().map(scope),
            channel: scope(channel),
        });

        let resolved = resolve(
            subject,
            bits(&case.everyone),
            overrides.as_ref(),
            space_id(),
        );

        assert_eq!(resolved, bits(&case.result), "{case:?}");
    }
}

#[test]
fn the_hierarchy_gives_the_same_answers() {
    for case in &FIXTURE.hierarchy {
        let (actor, target) = (standing(&case.actor), standing(&case.target));

        let answers = (
            actor.can_act_on(target),
            actor.can_edit_own_roles(),
            actor.can_edit_roles_of(target),
            actor.can_manage_role_at(case.position),
        );

        let expected = (
            case.act,
            case.edit_own_roles,
            case.edit_roles,
            case.manage_role,
        );
        assert_eq!(answers, expected, "{case:?}");
    }
}

#[test]
fn check_role_change_refuses_the_same_edits() {
    for case in &FIXTURE.role_change {
        let result = check_role_change(bits(&case.held), bits(&case.before), bits(&case.after));

        assert_eq!(code(result), case.refusal.as_deref(), "{case:?}");
    }
}

#[test]
fn check_override_change_refuses_the_same_edits() {
    for case in &FIXTURE.override_change {
        let [before, after] =
            [&case.before, &case.after].map(|side| side.as_ref().map_or_default(rule));

        let result = check_override_change(bits(&case.held), before, after);

        assert_eq!(code(result), case.refusal.as_deref(), "{case:?}");
    }
}

#[test]
fn role_version_is_the_same() {
    for case in &FIXTURE.role_version {
        assert_eq!(
            role_version(bits(&case.permissions)),
            case.version,
            "{case:?}"
        );
    }
}

#[test]
fn override_version_is_the_same() {
    for case in &FIXTURE.override_version {
        assert_eq!(
            override_version(case.row.as_ref().map(rule)),
            case.version,
            "{case:?}"
        );
    }
}

#[test]
fn a_set_of_overrides_reads_the_same() {
    for case in &FIXTURE.override_set {
        let channel = scope(&case.channel);

        let answers = (
            channel.is_hidden_from_everyone(space_id()),
            channel.follows(&scope(&case.category)),
            override_set_version(&channel),
        );

        assert_eq!(
            answers,
            (case.hidden, case.follows, case.version.clone()),
            "{case:?}"
        );
    }
}
