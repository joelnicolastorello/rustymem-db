//! Use case: describe a topic.

use rustymem_domain::{Description, TopicName};

use crate::error::AppError;
use crate::ports::{Clock, TopicRepository};

/// Creates a topic or changes its description.
pub struct DescribeTopic<'a> {
    topics: &'a dyn TopicRepository,
    clock: &'a dyn Clock,
}

impl<'a> DescribeTopic<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(topics: &'a dyn TopicRepository, clock: &'a dyn Clock) -> Self {
        Self { topics, clock }
    }

    /// Validates and saves the description.
    pub fn execute(&self, name: &str, description: &str) -> Result<(), AppError> {
        let name = TopicName::new(name)?;
        let description = Description::new(description)?;
        self.topics.describe(&name, &description, self.clock.now())
    }
}
