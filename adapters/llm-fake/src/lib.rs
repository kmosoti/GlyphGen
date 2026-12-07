#![forbid(unsafe_code)]

//! Deterministic `$0`-spend offline fake implementing [`glyphgen_ports::LlmPort`].

use std::collections::VecDeque;
use std::sync::Mutex;

use glyphgen_kernel::llm::LlmPrompt;
use glyphgen_ports::{LlmPort, PortError};

/// Deterministic in-memory LLM fake for offline unit/integration testing.
pub struct FakeLlm {
    responses: Mutex<VecDeque<String>>,
    recorded_prompts: Mutex<Vec<LlmPrompt>>,
}

impl FakeLlm {
    #[must_use]
    pub fn with_responses(responses: Vec<String>) -> Self {
        Self {
            responses: Mutex::new(VecDeque::from(responses)),
            recorded_prompts: Mutex::new(Vec::new()),
        }
    }

    /// Returns all prompts received so far.
    pub fn recorded_prompts(&self) -> Result<Vec<LlmPrompt>, PortError> {
        let guard = self
            .recorded_prompts
            .lock()
            .map_err(|e| PortError::Transport(format!("mutex poisoned: {e}")))?;
        Ok(guard.clone())
    }
}

impl LlmPort for FakeLlm {
    fn complete(&self, prompt: &LlmPrompt) -> Result<String, PortError> {
        {
            let mut prompts = self
                .recorded_prompts
                .lock()
                .map_err(|e| PortError::Transport(format!("mutex poisoned: {e}")))?;
            prompts.push(prompt.clone());
        }
        let mut queue = self
            .responses
            .lock()
            .map_err(|e| PortError::Transport(format!("mutex poisoned: {e}")))?;
        queue
            .pop_front()
            .ok_or_else(|| PortError::Transport("FakeLlm response queue exhausted".into()))
    }
}
