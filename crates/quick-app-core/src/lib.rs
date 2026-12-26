//! Shared application state and architecture profiles for Quick App templates.
//!
//! The same app core can be embedded in a single process (monolith), hosted by
//! an authoritative server for remote frontends (client-server), or replicated
//! between peers (mesh). Replicated fields use last-writer-wins registers with
//! Lamport stamps so nodes can merge snapshots deterministically without a
//! central coordinator.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Default sound volume matching the native backend preset.
pub const DEFAULT_SOUND_VOLUME: f64 = 0.30;
/// Default UI scale multiplier (100%).
pub const DEFAULT_UI_SCALE: f64 = 1.0;
/// Lowest supported UI scale multiplier (50%).
pub const MIN_UI_SCALE: f64 = 0.5;
/// Highest supported UI scale multiplier (200%).
pub const MAX_UI_SCALE: f64 = 2.0;
/// Default software frame cap matching the native backend preset.
pub const DEFAULT_MAX_FPS: u32 = 30;

/// Deployment architecture selected for a Quick App project.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Architecture {
    /// App core and frontend run in one process.
    Monolith,
    /// One authoritative host serves state to connected frontend clients.
    ClientServer,
    /// Every peer runs a node and replicates app state with other peers.
    Mesh,
}

impl Architecture {
    pub const ALL: [Self; 3] = [Self::Monolith, Self::ClientServer, Self::Mesh];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Monolith => "monolith",
            Self::ClientServer => "client-server",
            Self::Mesh => "mesh",
        }
    }

    pub const fn summary(self) -> &'static str {
        match self {
            Self::Monolith => "app core and frontend in one process",
            Self::ClientServer => "one authoritative host serving frontend clients",
            Self::Mesh => "peer-to-peer nodes replicating app state",
        }
    }

    /// Parse a template architecture name or common alias.
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "monolith" | "monolithic" | "single" | "single-process" => Some(Self::Monolith),
            "client-server" | "client_server" | "client server" | "server" => {
                Some(Self::ClientServer)
            }
            "mesh" | "node-node" | "node_node" | "node to node" | "p2p" => Some(Self::Mesh),
            _ => None,
        }
    }
}

impl Default for Architecture {
    fn default() -> Self {
        Self::Monolith
    }
}

impl fmt::Display for Architecture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Strength of a vibration pulse, shared by all architecture profiles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VibrationStrength {
    Weak,
    #[default]
    Normal,
    Strong,
}

impl VibrationStrength {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Weak => "Weak",
            Self::Normal => "Normal",
            Self::Strong => "Strong",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "weak" => Some(Self::Weak),
            "normal" => Some(Self::Normal),
            "strong" => Some(Self::Strong),
            _ => None,
        }
    }
}

/// Lamport timestamp with a node-id tie breaker.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    pub counter: u64,
    pub node: String,
}

impl Stamp {
    fn newer_than(&self, other: &Self) -> bool {
        (self.counter, &self.node) > (other.counter, &other.node)
    }
}

/// One replicated value plus the stamp of its last writer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Versioned<T> {
    value: T,
    stamp: Stamp,
}

impl<T: Default> Default for Versioned<T> {
    fn default() -> Self {
        Self {
            value: T::default(),
            stamp: Stamp::default(),
        }
    }
}

/// Replicated application state shared by monolith, client-server and mesh
/// profiles.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AppCore {
    node_id: String,
    clock: u64,
    inverted: Versioned<bool>,
    sound_enabled: Versioned<bool>,
    vibration_enabled: Versioned<bool>,
    sound_volume: Versioned<f64>,
    max_fps: Versioned<Option<u32>>,
    vibration_strength: Versioned<VibrationStrength>,
    #[serde(default = "default_ui_scale")]
    ui_scale: Versioned<f64>,
}

fn default_ui_scale() -> Versioned<f64> {
    Versioned {
        value: DEFAULT_UI_SCALE,
        stamp: Stamp::default(),
    }
}

impl Default for AppCore {
    fn default() -> Self {
        Self::new("local")
    }
}

impl AppCore {
    /// Create a node state with the template's default settings.
    pub fn new(node_id: impl Into<String>) -> Self {
        Self {
            node_id: node_id.into(),
            clock: 0,
            inverted: Versioned::default(),
            sound_enabled: Versioned {
                value: true,
                stamp: Stamp::default(),
            },
            vibration_enabled: Versioned {
                value: true,
                stamp: Stamp::default(),
            },
            sound_volume: Versioned {
                value: DEFAULT_SOUND_VOLUME,
                stamp: Stamp::default(),
            },
            max_fps: Versioned {
                value: Some(DEFAULT_MAX_FPS),
                stamp: Stamp::default(),
            },
            vibration_strength: Versioned::default(),
            ui_scale: default_ui_scale(),
        }
    }

    pub fn node_id(&self) -> &str {
        &self.node_id
    }

    pub fn clock(&self) -> u64 {
        self.clock
    }

    pub fn inverted(&self) -> bool {
        self.inverted.value
    }

    pub fn sound_enabled(&self) -> bool {
        self.sound_enabled.value
    }

    pub fn vibration_enabled(&self) -> bool {
        self.vibration_enabled.value
    }

    pub fn sound_volume(&self) -> f64 {
        self.sound_volume.value
    }

    pub fn max_fps(&self) -> Option<u32> {
        self.max_fps.value
    }

    pub fn vibration_strength(&self) -> VibrationStrength {
        self.vibration_strength.value
    }

    pub fn ui_scale(&self) -> f64 {
        self.ui_scale.value
    }

    pub fn set_inverted(&mut self, value: bool) -> bool {
        Self::update(&self.node_id, &mut self.clock, &mut self.inverted, value)
    }

    pub fn set_sound_enabled(&mut self, value: bool) -> bool {
        Self::update(&self.node_id, &mut self.clock, &mut self.sound_enabled, value)
    }

    pub fn set_vibration_enabled(&mut self, value: bool) -> bool {
        Self::update(
            &self.node_id,
            &mut self.clock,
            &mut self.vibration_enabled,
            value,
        )
    }

    pub fn set_sound_volume(&mut self, value: f64) -> bool {
        let value = value.clamp(0.0, 1.0);
        Self::update(&self.node_id, &mut self.clock, &mut self.sound_volume, value)
    }

    pub fn set_max_fps(&mut self, value: Option<u32>) -> bool {
        Self::update(&self.node_id, &mut self.clock, &mut self.max_fps, value)
    }

    pub fn set_vibration_strength(&mut self, value: VibrationStrength) -> bool {
        Self::update(
            &self.node_id,
            &mut self.clock,
            &mut self.vibration_strength,
            value,
        )
    }

    pub fn set_ui_scale(&mut self, value: f64) -> bool {
        let value = value.clamp(MIN_UI_SCALE, MAX_UI_SCALE);
        Self::update(&self.node_id, &mut self.clock, &mut self.ui_scale, value)
    }

    fn update<T: PartialEq>(
        node_id: &str,
        clock: &mut u64,
        slot: &mut Versioned<T>,
        value: T,
    ) -> bool {
        if slot.value == value {
            return false;
        }
        *clock = clock.saturating_add(1);
        *slot = Versioned {
            value,
            stamp: Stamp {
                counter: *clock,
                node: node_id.to_string(),
            },
        };
        true
    }

    fn merge_field<T: Clone + PartialEq>(local: &mut Versioned<T>, remote: &Versioned<T>) -> bool {
        if !remote.stamp.newer_than(&local.stamp) {
            return false;
        }
        let changed = local.value != remote.value;
        *local = remote.clone();
        changed
    }

    /// Merge another node's snapshot into this state. Returns whether any
    /// visible value changed. The merge is commutative, associative and
    /// idempotent, so every node converges after exchanging snapshots.
    pub fn merge(&mut self, remote: &AppCore) -> bool {
        self.clock = self.clock.max(remote.clock);
        let mut changed = false;
        changed |= Self::merge_field(&mut self.inverted, &remote.inverted);
        changed |= Self::merge_field(&mut self.sound_enabled, &remote.sound_enabled);
        changed |= Self::merge_field(&mut self.vibration_enabled, &remote.vibration_enabled);
        changed |= Self::merge_field(&mut self.sound_volume, &remote.sound_volume);
        changed |= Self::merge_field(&mut self.max_fps, &remote.max_fps);
        changed |= Self::merge_field(&mut self.vibration_strength, &remote.vibration_strength);
        changed |= Self::merge_field(&mut self.ui_scale, &remote.ui_scale);
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_architecture_names_and_aliases() {
        assert_eq!(Architecture::parse("monolith"), Some(Architecture::Monolith));
        assert_eq!(Architecture::parse("Monolithic"), Some(Architecture::Monolith));
        assert_eq!(
            Architecture::parse("client-server"),
            Some(Architecture::ClientServer)
        );
        assert_eq!(Architecture::parse("node-node"), Some(Architecture::Mesh));
        assert_eq!(Architecture::parse("mesh"), Some(Architecture::Mesh));
        assert_eq!(Architecture::parse("something-else"), None);
        assert_eq!(Architecture::Monolith.to_string(), "monolith");
    }

    #[test]
    fn replicated_state_merges_to_same_values_on_both_nodes() {
        let mut a = AppCore::new("a");
        let mut b = AppCore::new("b");
        assert!(a.set_inverted(true));
        assert!(a.set_sound_volume(0.8));
        assert!(b.set_sound_enabled(false));
        assert!(b.set_max_fps(Some(60)));
        assert!(b.set_vibration_strength(VibrationStrength::Weak));
        assert!(a.set_ui_scale(1.5));

        assert!(a.merge(&b));
        assert!(b.merge(&a));
        assert!(!a.merge(&b));
        assert!(!b.merge(&a));

        for state in [&a, &b] {
            assert!(state.inverted());
            assert!(!state.sound_enabled());
            assert_eq!(state.sound_volume(), 0.8);
            assert_eq!(state.max_fps(), Some(60));
            assert_eq!(state.vibration_strength(), VibrationStrength::Weak);
            assert_eq!(state.ui_scale(), 1.5);
        }
    }

    #[test]
    fn ui_scale_is_clamped_and_round_trips() {
        let mut core = AppCore::new("local");
        assert_eq!(core.ui_scale(), DEFAULT_UI_SCALE);
        assert!(core.set_ui_scale(9.0));
        assert_eq!(core.ui_scale(), MAX_UI_SCALE);
        assert!(core.set_ui_scale(0.1));
        assert_eq!(core.ui_scale(), MIN_UI_SCALE);
        assert!(!core.set_ui_scale(MIN_UI_SCALE));
    }

    #[test]
    fn conflicting_writes_resolve_by_stamp_and_node_id() {
        let mut a = AppCore::new("a");
        let mut b = AppCore::new("b");
        a.set_sound_volume(0.2);
        b.set_sound_volume(0.9);
        let a2 = a.clone();
        let b2 = b.clone();
        a.merge(&b2);
        b.merge(&a2);
        assert_eq!(a.sound_volume(), b.sound_volume());
    }

    #[test]
    fn local_write_after_merge_wins_with_higher_clock() {
        let mut a = AppCore::new("a");
        let mut b = AppCore::new("b");
        for _ in 0..5 {
            b.set_sound_volume(b.sound_volume() + 0.05);
        }
        a.merge(&b);
        a.set_sound_volume(0.1);
        b.merge(&a);
        assert_eq!(a.sound_volume(), 0.1);
        assert_eq!(b.sound_volume(), 0.1);
    }
}
