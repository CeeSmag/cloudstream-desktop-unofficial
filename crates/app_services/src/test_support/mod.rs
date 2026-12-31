//! Fakes shared by the service tests.
mod fake_gateway;
mod fake_player;
mod fake_site;
mod fixed_clock;

pub(crate) use fake_gateway::FakeGateway;
pub(crate) use fake_player::{FakePlayer, PlayerAnswers};
pub(crate) use fake_site::{listed, plugin_file, repository_url, FakeSite};
pub(crate) use fixed_clock::FixedClock;
