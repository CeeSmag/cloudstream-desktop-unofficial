//! A person in the cast of a title, and how providers send the cast list.

use serde::{Deserialize, Deserializer, Serialize};

/// A person in the cast of a title.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CastMember {
    /// Name of the person.
    pub name: String,
    /// Photo.
    pub image: Option<String>,
    /// Main, supporting or background, when the provider says.
    pub role: Option<String>,
}

/// How providers send one cast entry: the person nested inside the entry.
#[derive(Deserialize)]
struct RawCastMember {
    actor: RawActor,
    #[serde(default)]
    role: Option<String>,
}

#[derive(Deserialize)]
struct RawActor {
    #[serde(default)]
    name: String,
    #[serde(default)]
    image: Option<String>,
}

/// Reads the provider's `actors` list (`[{"actor": {...}, "role": ...}]`); `null` is no cast.
pub(crate) fn cast_list<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<CastMember>, D::Error> {
    let raw = Option::<Vec<RawCastMember>>::deserialize(deserializer)?;
    Ok(raw
        .unwrap_or_default()
        .into_iter()
        .map(|entry| CastMember {
            name: entry.actor.name,
            image: entry.actor.image,
            role: entry.role,
        })
        .collect())
}
