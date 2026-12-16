//! Personas: the kind of user the agent plays while it works through the goals.
//!
//! A plan can list built-in personas by id or describe its own:
//!
//! ```yaml
//! personas:
//!   - first-time-visitor
//!   - impatient
//!   - name: Screen-magnifier user
//!     description: Zooms in, reads slowly and scrolls a lot before acting.
//! ```
//!
//! Every goal then runs once per browser and persona. The description comes
//! from the plan (trusted, like the goals) and only changes how the agent
//! behaves: the action set, scope and secrets rules stay the same.

use serde::{Deserialize, Serialize};

/// One persona, as stored in plans and reports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Persona {
    /// Lowercase letters, digits and `-`; used in folder names and links.
    pub id: String,
    pub name: String,
    /// How this user behaves, in plain English. Given to the agent.
    pub description: String,
}

/// Built-in personas: `(id, name, description)`.
pub const BUILT_IN: &[(&str, &str, &str)] = &[
    (
        "first-time-visitor",
        "First-time visitor",
        "You have never used this site and know nothing about how it is organised. Find your way only \
         through what the page shows: navigation, headings, labels and buttons. Never type URLs you have \
         not seen on the page. If something is hard to find or unclear, say so in your reasons, and \
         report it as a low-severity bug when a typical new user would give up.",
    ),
    (
        "impatient",
        "Impatient user",
        "You are in a hurry. Act as soon as a control is visible, do not wait for loading to finish, \
         click a submit button twice if nothing seems to happen, and use the site's back links to retry. \
         Report anything that breaks under this treatment: duplicate orders or submissions, lost input, \
         stuck spinners, errors.",
    ),
    (
        "error-prone",
        "Error-prone user",
        "You make the mistakes real people make. Before entering correct values, try some of: leaving \
         required fields empty, a typo, extra spaces, the wrong format (letters in a number field, a \
         date in another style), a very long value. Check that each mistake gets a clear message and that \
         you can recover without losing what you typed. Then complete the goal with correct values.",
    ),
    (
        "power-user",
        "Power user",
        "You use this site every day and want to be fast. Prefer search, direct links and keyboard keys \
         (Enter to submit, Escape to close) over long click paths, and fill forms quickly. Report anything \
         that slows an experienced user down or breaks when used quickly.",
    ),
];

impl Persona {
    /// A built-in persona by id.
    pub fn built_in(id: &str) -> Option<Persona> {
        BUILT_IN
            .iter()
            .find(|(i, _, _)| *i == id)
            .map(|(id, name, description)| Persona {
                id: (*id).into(),
                name: (*name).into(),
                description: (*description).into(),
            })
    }

    /// Ids of the built-in personas, for messages and `--help`.
    pub fn built_in_ids() -> Vec<&'static str> {
        BUILT_IN.iter().map(|(id, _, _)| *id).collect()
    }
}

/// `chromium` without a persona, `chromium-impatient` with one: the name of a
/// lane's evidence folder and the prefix of its links in the report.
pub fn lane_id(engine: impl std::fmt::Display, persona: Option<&Persona>) -> String {
    match persona {
        Some(p) => format!("{engine}-{}", p.id),
        None => engine.to_string(),
    }
}

/// Lowercase slug of `name`: letters and digits kept, everything else `-`.
fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out.truncate(40);
    out.trim_end_matches('-').to_string()
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 40
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !id.starts_with('-')
        && !id.ends_with('-')
}

#[derive(Deserialize)]
#[serde(untagged)]
enum PersonaSetting {
    BuiltIn(String),
    Custom {
        #[serde(default)]
        id: Option<String>,
        name: String,
        description: String,
    },
}

impl<'de> Deserialize<'de> for Persona {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        match PersonaSetting::deserialize(d)? {
            PersonaSetting::BuiltIn(id) => Persona::built_in(&id).ok_or_else(|| {
                D::Error::custom(format!(
                    "unknown persona `{id}`; built-in personas are {}, or give `name` and `description`",
                    Persona::built_in_ids().join(", ")
                ))
            }),
            PersonaSetting::Custom {
                id,
                name,
                description,
            } => {
                let name = name.trim().to_string();
                let description = description.trim().to_string();
                if name.is_empty() || description.is_empty() {
                    return Err(D::Error::custom(
                        "a custom persona needs a `name` and a `description`",
                    ));
                }
                let id = id.unwrap_or_else(|| slug(&name));
                if !valid_id(&id) {
                    return Err(D::Error::custom(format!(
                        "persona id `{id}` must be 1-40 lowercase letters, digits or `-`"
                    )));
                }
                Ok(Persona {
                    id,
                    name,
                    description,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(yaml: &str) -> Result<Vec<Persona>, serde_yaml::Error> {
        serde_yaml::from_str(yaml)
    }

    #[test]
    fn built_ins_by_id_and_custom_ones_by_name() {
        let p = parse(
            "- impatient\n- name: Screen-magnifier user!\n  description: Zooms in.\n- id: nan\n  name: Grandma\n  description: Reads slowly.\n",
        )
        .unwrap();
        assert_eq!(p[0].name, "Impatient user");
        assert!(p[0].description.contains("click a submit button twice"));
        assert_eq!(p[1].id, "screen-magnifier-user");
        assert_eq!(p[1].description, "Zooms in.");
        assert_eq!(p[2].id, "nan");
    }

    #[test]
    fn rejects_unknown_ids_and_unsafe_or_empty_ones() {
        let err = parse("- hacker\n").unwrap_err().to_string();
        assert!(err.contains("unknown persona `hacker`"), "{err}");
        assert!(err.contains("first-time-visitor"), "{err}");
        for bad in [
            "- id: ../x\n  name: X\n  description: d\n",
            "- id: Upper\n  name: X\n  description: d\n",
            "- name: '!!!'\n  description: d\n",
            "- name: X\n  description: '  '\n",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn reports_round_trip() {
        let p = Persona::built_in("power-user").unwrap();
        let json = serde_json::to_string(&p).unwrap();
        assert_eq!(serde_json::from_str::<Persona>(&json).unwrap(), p);
    }

    #[test]
    fn every_built_in_is_usable() {
        for id in Persona::built_in_ids() {
            assert!(valid_id(id), "{id}");
            assert!(Persona::built_in(id).unwrap().description.len() > 80);
        }
    }

    #[test]
    fn lane_ids() {
        assert_eq!(lane_id("chromium", None), "chromium");
        let p = Persona::built_in("impatient").unwrap();
        assert_eq!(lane_id("webkit", Some(&p)), "webkit-impatient");
        assert_eq!(slug("  Ünïcode -- Name  "), "n-code-name");
    }
}
