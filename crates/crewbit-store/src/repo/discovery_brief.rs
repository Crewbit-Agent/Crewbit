//! The structured Project Brief (#226). This is the authoritative data model: nothing is parsed out of Markdown.
//! Sections may be empty (nothing is invented to fill them); unknown fields are refused.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::crew_auto::contains_secret;

pub const SECTIONS: [&str; 7] = [
    "overview",
    "objectives",
    "requirements",
    "features",
    "technical",
    "planning",
    "decisions",
];
const ITEM: usize = 500;
const TEXT: usize = 2000;
const LIST: usize = 40;
/// Whole brief, serialised.
pub const MAX_BRIEF_BYTES: usize = 48 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Overview {
    pub name: String,
    pub description: String,
    pub problem: String,
    pub vision: String,
    pub target_users: Vec<String>,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Objectives {
    pub business: Vec<String>,
    pub user: Vec<String>,
    pub success_criteria: Vec<String>,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Requirements {
    pub functional: Vec<String>,
    pub non_functional: Vec<String>,
    pub constraints: Vec<String>,
    pub exclusions: Vec<String>,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Feature {
    pub title: String,
    /// `must`, `should`, `could` or empty.
    pub priority: String,
    pub behaviour: String,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Technical {
    pub architecture: String,
    pub technology: Vec<String>,
    pub platforms: Vec<String>,
    pub deployment: String,
    pub integrations: Vec<String>,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Planning {
    pub milestones: Vec<String>,
    pub risks: Vec<String>,
    pub assumptions: Vec<String>,
    pub dependencies: Vec<String>,
    pub open_questions: Vec<String>,
    pub next_steps: Vec<String>,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Decision {
    pub text: String,
    /// `confirmed` (owner only), `recommended` or `unresolved`.
    pub status: String,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Brief {
    pub overview: Overview,
    pub objectives: Objectives,
    pub requirements: Requirements,
    pub features: Vec<Feature>,
    pub technical: Technical,
    pub planning: Planning,
    pub decisions: Vec<Decision>,
}

fn walk(v: &Value) -> Result<(), &'static str> {
    match v {
        Value::String(s) if s.chars().count() > TEXT => Err("BRIEF_TEXT_TOO_LONG"),
        Value::String(s) if contains_secret(s) => Err("SECRET_IN_CONTENT"),
        Value::Array(a) => {
            if a.len() > LIST {
                return Err("BRIEF_LIST_TOO_LONG");
            }
            if a.iter()
                .any(|x| x.as_str().is_some_and(|s| s.chars().count() > ITEM))
            {
                return Err("BRIEF_TEXT_TOO_LONG");
            }
            a.iter().try_for_each(walk)
        }
        Value::Object(o) => o.values().try_for_each(walk),
        _ => Ok(()),
    }
}

impl Brief {
    /// Strictly parse and bound a brief.
    ///
    /// # Errors
    /// A stable code; nothing is partially accepted.
    pub fn parse(v: &Value) -> Result<Self, &'static str> {
        if v.to_string().len() > MAX_BRIEF_BYTES {
            return Err("BRIEF_TOO_LARGE");
        }
        walk(v)?;
        let b: Self = serde_json::from_value(v.clone()).map_err(|_| "BRIEF_MALFORMED")?;
        if b.features
            .iter()
            .any(|f| !matches!(f.priority.as_str(), "" | "must" | "should" | "could"))
            || b.decisions.iter().any(|d| {
                !matches!(
                    d.status.as_str(),
                    "confirmed" | "recommended" | "unresolved"
                ) || d.text.trim().is_empty()
            })
        {
            return Err("BRIEF_MALFORMED");
        }
        Ok(b)
    }

    fn section(&self, name: &str) -> Value {
        serde_json::to_value(self).map_or(Value::Null, |v| v[name].clone())
    }

    /// Sections whose content differs.
    #[must_use]
    pub fn changed(&self, other: &Self) -> Vec<&'static str> {
        SECTIONS
            .into_iter()
            .filter(|s| self.section(s) != other.section(s))
            .collect()
    }

    /// `self` with the named sections taken from `from`.
    #[must_use]
    pub fn take(&self, from: &Self, sections: &[String]) -> Self {
        let mut out = self.clone();
        for s in sections {
            match s.as_str() {
                "overview" => out.overview.clone_from(&from.overview),
                "objectives" => out.objectives.clone_from(&from.objectives),
                "requirements" => out.requirements.clone_from(&from.requirements),
                "features" => out.features.clone_from(&from.features),
                "technical" => out.technical.clone_from(&from.technical),
                "planning" => out.planning.clone_from(&from.planning),
                "decisions" => out.decisions.clone_from(&from.decisions),
                _ => {}
            }
        }
        out.keep_confirmed(self);
        out
    }

    /// A Crew proposal cannot confirm anything: only decisions the owner already confirmed keep that status, and none
    /// of those is dropped or downgraded.
    pub fn keep_confirmed(&mut self, owner: &Self) {
        let confirmed: Vec<&Decision> = owner
            .decisions
            .iter()
            .filter(|d| d.status == "confirmed")
            .collect();
        for d in &mut self.decisions {
            if d.status == "confirmed" && !confirmed.iter().any(|c| c.text == d.text) {
                d.status = "recommended".into();
            }
        }
        for c in confirmed {
            match self.decisions.iter_mut().find(|d| d.text == c.text) {
                Some(d) => d.status = "confirmed".into(),
                None => self.decisions.push(c.clone()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn strict_bounded_and_never_self_confirmed() {
        assert_eq!(Brief::parse(&json!({})), Ok(Brief::default()));
        for bad in [
            json!({"surprise": 1}),
            json!({"features":[{"title":"x","priority":"urgent"}]}),
            json!({"decisions":[{"text":"x","status":"approved"}]}),
            json!("# Brief\n- markdown"),
        ] {
            assert!(Brief::parse(&bad).is_err(), "{bad}");
        }
        assert_eq!(
            Brief::parse(
                &json!({"overview":{"name":"-----BEGIN RSA PRIVATE KEY-----\nxx\nPRIVATE KEY"}})
            ),
            Err("SECRET_IN_CONTENT")
        );
        let owner =
            Brief::parse(&json!({"decisions":[{"text":"Use SQLite","status":"confirmed"}]}))
                .unwrap();
        let mut proposal =
            Brief::parse(&json!({"decisions":[{"text":"Use Postgres","status":"confirmed"}]}))
                .unwrap();
        proposal.keep_confirmed(&owner);
        assert_eq!(proposal.decisions[0].status, "recommended");
        assert_eq!(proposal.decisions[1], owner.decisions[0]);
    }
}
