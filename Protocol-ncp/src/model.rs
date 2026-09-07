// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
use serde_json::{json, Value};

use crate::message::ElementId;

// The MS-05 object tree this device exposes, and the ONE place its shape is
// decided. PLAN-317.01's first Do item is exactly this decision, because it
// "changes the size of the work by an order of magnitude": a root block, the
// two managers, and the two workers APK.audio actually has a control surface
// for. NOT full IS-08 channel mapping -- there is no channel-mapping surface in
// this repository to model, and modelling one that does not exist is how a
// device model starts describing an intention instead of a device.
//
// READ THIS BEFORE TRUSTING A NUMBER IN THIS FILE. Class IDs, property IDs and
// the standard property names are MS-05-02's, and MS-05-02 is NOT harvested
// into this repository -- only IS-12 is. Three of them ARE citable, because the
// IS-12 documentation quotes them in worked examples:
//
//   [1,3,1] NcDeviceManager, [1,3,2] NcClassManager, oid 1 = the root block
//                                    -- docs/Exploring_the_device_model.md
//   1p1 classId, 1p6 userLabel, 1m1 Get, 1m2 Set
//                                    -- docs/Sending_commands.md
//   2p2 members                      -- docs/Exploring_the_device_model.md
//   3p1 controlClasses, 3m1/3m2      -- docs/Class_definition_discovery.md
//
// Everything else below is carried in from the specification and cannot be
// checked here. It is marked `UNCITED` at the point of use.

/// The IEEE OUI or CID this repository registers its non-standard control
/// classes under, as MS-05-02's negative authority key.
///
/// **THIS IS A PLACEHOLDER AND THE DEVICE IS NOT CONFORMANT WHILE IT STANDS.**
/// MS-05-02 requires a class that diverges from the standard tree to insert the
/// author's organization identifier at the point of divergence, and APK.audio
/// has no registered OUI or CID anywhere in this repository -- searched
/// 2026-09-04, the only OUIs present are other vendors', in the AVB tables.
/// Two devices from two authors both using -1 collide, which is the exact
/// failure the authority key exists to prevent. PLAN-317.01 carries this as a
/// BLOCKED item: it is a registration, not a code change.
pub const AUTHORITY_KEY_UNREGISTERED: i32 = -1;

/// Where a property's value actually lives.
///
/// Two of them are not stored anywhere: a block's `members` and the class
/// catalogue are views OF the tree, so storing them would be a second copy that
/// goes stale the moment a member is added. They are computed at Get time.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PropertySource {
    Stored,
    BlockMembers,
    ControlClasses,
}

/// A numeric range a Set must fall inside. UNCITED as a *structure* -- MS-05-02
/// calls this `NcParameterConstraintsNumber` and gives it a step as well --
/// but the RANGE is cited: the source document asks for "a Stereo Gain
/// NcWorker object with a gain property and constraints limiting it from
/// -100dB to +20dB".
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Constraint {
    pub minimum: f64,
    pub maximum: f64,
}

/// One property of one object.
#[derive(Clone, Debug)]
pub struct PropertySlot {
    pub id: ElementId,
    pub name: &'static str,
    pub writable: bool,
    pub value: Value,
    pub constraint: Option<Constraint>,
    pub source: PropertySource,
}

impl PropertySlot {
    fn readonly(id: ElementId, name: &'static str, value: Value) -> PropertySlot {
        PropertySlot {
            id,
            name,
            writable: false,
            value,
            constraint: None,
            source: PropertySource::Stored,
        }
    }

    fn writable(id: ElementId, name: &'static str, value: Value) -> PropertySlot {
        PropertySlot {
            id,
            name,
            writable: true,
            value,
            constraint: None,
            source: PropertySource::Stored,
        }
    }

    fn derived(id: ElementId, name: &'static str, source: PropertySource) -> PropertySlot {
        PropertySlot {
            id,
            name,
            writable: false,
            value: Value::Null,
            constraint: None,
            source,
        }
    }

    fn bounded(mut self, minimum: f64, maximum: f64) -> PropertySlot {
        self.constraint = Some(Constraint { minimum, maximum });
        self
    }
}

/// One object in the tree, whatever its class. A single struct rather than a
/// trait per class: every class here differs only in its classId, its role and
/// which properties it carries, and none of them has behaviour of its own. A
/// trait object would buy nothing and would stop the tree being `Clone`.
#[derive(Clone, Debug)]
pub struct Member {
    pub oid: u32,
    pub role: &'static str,
    pub class_id: Vec<i32>,
    pub owner: Option<u32>,
    pub constant_oid: bool,
    pub description: &'static str,
    pub properties: Vec<PropertySlot>,
}

impl Member {
    pub fn property(&self, id: ElementId) -> Option<&PropertySlot> {
        self.properties.iter().find(|slot| slot.id == id)
    }

    pub fn property_mut(&mut self, id: ElementId) -> Option<&mut PropertySlot> {
        self.properties.iter_mut().find(|slot| slot.id == id)
    }

    /// The `NcBlockMemberDescriptor` a block's `members` property is a sequence
    /// of. Field-for-field the shape quoted in Exploring_the_device_model.md.
    pub fn descriptor(&self) -> Value {
        let label = self
            .property(ElementId::new(1, 6))
            .map(|slot| slot.value.clone())
            .unwrap_or(Value::Null);
        json!({
            "role": self.role,
            "oid": self.oid,
            "constantOid": self.constant_oid,
            "classId": self.class_id,
            "userLabel": label,
            "owner": self.owner,
            "description": self.description,
        })
    }
}

/// The OID-addressed tree. A `Vec` and not a map: five members, always walked
/// in OID order, and the descriptor sequence a block returns has to be stable
/// across runs or two Gets of `members` disagree.
#[derive(Clone, Debug)]
pub struct DeviceModel {
    pub members: Vec<Member>,
}

/// OIDs, fixed. All five are `constantOid: true`, which is the claim that they
/// do not change across a device restart -- so they may not be assigned.
pub const OID_ROOT: u32 = 1;
pub const OID_DEVICE: u32 = 2;
pub const OID_CLASSES: u32 = 3;
pub const OID_GAIN: u32 = 4;
pub const OID_MUTE: u32 = 5;

/// The generic NcObject properties every member carries. UNCITED except 1p1
/// and 1p6. `userLabel` is the only writable one, and it is the property the
/// specification's own worked Set example uses.
fn base_properties(member: &Member, label: &str) -> Vec<PropertySlot> {
    vec![
        PropertySlot::readonly(ElementId::new(1, 1), "classId", json!(member.class_id)),
        PropertySlot::readonly(ElementId::new(1, 2), "oid", json!(member.oid)),
        PropertySlot::readonly(ElementId::new(1, 3), "constantOid", json!(member.constant_oid)),
        PropertySlot::readonly(ElementId::new(1, 4), "owner", json!(member.owner)),
        PropertySlot::readonly(ElementId::new(1, 5), "role", json!(member.role)),
        PropertySlot::writable(ElementId::new(1, 6), "userLabel", json!(label)),
    ]
}

fn assemble(
    oid: u32,
    role: &'static str,
    class_id: Vec<i32>,
    owner: Option<u32>,
    description: &'static str,
    label: &str,
    extra: Vec<PropertySlot>,
) -> Member {
    let mut member = Member {
        oid,
        role,
        class_id,
        owner,
        constant_oid: true,
        description,
        properties: Vec::new(),
    };
    member.properties = base_properties(&member, label);
    member.properties.extend(extra);
    member
}

impl DeviceModel {
    /// The APK.audio device model as PLAN-317.01 settled it.
    pub fn apk_audio() -> DeviceModel {
        let root = assemble(
            OID_ROOT,
            "root",
            vec![1, 1],
            None,
            "The root block",
            "APK.audio",
            vec![
                PropertySlot::readonly(ElementId::new(2, 1), "enabled", json!(true)),
                PropertySlot::derived(ElementId::new(2, 2), "members", PropertySource::BlockMembers),
            ],
        );

        let device = assemble(
            OID_DEVICE,
            "DeviceManager",
            vec![1, 3, 1],
            Some(OID_ROOT),
            "The device manager offers information about the product this device is representing",
            "Device manager",
            vec![
                PropertySlot::readonly(ElementId::new(3, 1), "ncVersion", json!("v1.0.0")),
                PropertySlot::readonly(
                    ElementId::new(3, 2),
                    "manufacturer",
                    json!({ "name": "APK.audio", "organizationId": Value::Null, "website": Value::Null }),
                ),
                PropertySlot::readonly(
                    ElementId::new(3, 3),
                    "product",
                    json!({
                        "name": "APK.audio control device",
                        "key": "apkaudio-ncp",
                        "revisionLevel": env!("CARGO_PKG_VERSION"),
                    }),
                ),
            ],
        );

        let classes = assemble(
            OID_CLASSES,
            "ClassManager",
            vec![1, 3, 2],
            Some(OID_ROOT),
            "The class manager offers access to control class and data type descriptors",
            "Class manager",
            vec![PropertySlot::derived(
                ElementId::new(3, 1),
                "controlClasses",
                PropertySource::ControlClasses,
            )],
        );

        let gain = assemble(
            OID_GAIN,
            "Gain",
            vec![1, 2, AUTHORITY_KEY_UNREGISTERED, 1],
            Some(OID_ROOT),
            "Stereo output gain",
            "Gain",
            vec![
                PropertySlot::writable(ElementId::new(2, 1), "enabled", json!(true)),
                PropertySlot::writable(ElementId::new(3, 1), "setPoint", json!(0.0))
                    .bounded(-100.0, 20.0),
            ],
        );

        let mute = assemble(
            OID_MUTE,
            "Mute",
            vec![1, 2, AUTHORITY_KEY_UNREGISTERED, 2],
            Some(OID_ROOT),
            "Stereo output mute",
            "Mute",
            vec![
                PropertySlot::writable(ElementId::new(2, 1), "enabled", json!(true)),
                PropertySlot::writable(ElementId::new(3, 1), "state", json!(false)),
            ],
        );

        DeviceModel { members: vec![root, device, classes, gain, mute] }
    }

    pub fn member(&self, oid: u32) -> Option<&Member> {
        self.members.iter().find(|member| member.oid == oid)
    }

    pub fn member_mut(&mut self, oid: u32) -> Option<&mut Member> {
        self.members.iter_mut().find(|member| member.oid == oid)
    }

    /// The descriptors of everything a block owns. `recurse` is the argument
    /// GetMemberDescriptors (2m1) takes; with a one-level tree it changes
    /// nothing today, and it is honoured anyway so that adding a nested block
    /// later does not silently return a wrong answer.
    pub fn member_descriptors(&self, owner: u32, recurse: bool) -> Vec<Value> {
        let mut out = Vec::new();
        for member in self.members.iter().filter(|member| member.owner == Some(owner)) {
            out.push(member.descriptor());
            if recurse {
                out.extend(self.member_descriptors(member.oid, true));
            }
        }
        out
    }

    /// What the ClassManager reports. One descriptor per DISTINCT classId in
    /// the tree, so the catalogue cannot claim a class no object here is.
    pub fn control_classes(&self) -> Vec<Value> {
        let mut out: Vec<Value> = Vec::new();
        let mut seen: Vec<Vec<i32>> = Vec::new();
        for member in &self.members {
            if seen.contains(&member.class_id) {
                continue;
            }
            seen.push(member.class_id.clone());
            let names: Vec<Value> = member
                .properties
                .iter()
                .map(|slot| {
                    json!({
                        "id": { "level": slot.id.level, "index": slot.id.index },
                        "name": slot.name,
                        "isReadOnly": !slot.writable,
                    })
                })
                .collect();
            out.push(json!({
                "classId": member.class_id,
                "name": member.role,
                "description": member.description,
                "properties": names,
            }));
        }
        out
    }
}
