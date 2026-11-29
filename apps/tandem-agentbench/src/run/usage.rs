//! Where a run's tokens went: usage per turn, and what the input splits into.
//!
//! Every turn is one model call, and each call re-sends the whole context. The first
//! turn's input is the fixed context: the system prompt, the tool definitions and the
//! task. Every later turn sends that again, plus the conversation so far. So a run's
//! input is `turns × fixed context`, plus the history: earlier replies and tool results,
//! re-sent on every turn after they arrive.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Token counts as the API reports them for one call, or summed over many.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Usage {
    /// Input tokens that were neither read from nor written to the cache.
    pub fresh: u64,
    /// Input tokens read from the prompt cache.
    pub cache_read: u64,
    /// Input tokens written to the prompt cache, at either lifetime.
    pub cache_write: u64,
    /// The part of `cache_write` written with the one hour lifetime.
    pub cache_write_1h: u64,
    /// Output tokens, thinking included.
    pub output: u64,
}

impl Usage {
    /// Reads an API `usage` object.
    pub fn from_json(usage: &Value) -> Self {
        let n = |key: &str| usage.get(key).and_then(Value::as_u64).unwrap_or(0);
        Self {
            fresh: n("input_tokens"),
            cache_read: n("cache_read_input_tokens"),
            cache_write: n("cache_creation_input_tokens"),
            cache_write_1h: usage
                .pointer("/cache_creation/ephemeral_1h_input_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0),
            output: n("output_tokens"),
        }
    }

    /// Every input token the call sent, cached or not.
    pub fn input(&self) -> u64 {
        self.fresh + self.cache_read + self.cache_write
    }

    /// Input and output together.
    pub fn total(&self) -> u64 {
        self.input() + self.output
    }
}

/// One model call.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Turn {
    /// What the call used. The stream reports output before the call ends, so a
    /// turn's `output` can be low. The run's total output, from the final result, is
    /// exact.
    pub usage: Usage,
    /// Bytes of tool result text that arrived since the previous turn.
    pub result_bytes: usize,
    /// Images, such as screenshots, among the tool results since the previous turn.
    pub images: u32,
    /// Bytes of the tool inputs this call wrote, as JSON.
    pub tool_input_bytes: usize,
    /// Bytes of the text this call wrote.
    pub text_bytes: usize,
    /// Whether this call thought. The stream shows that it did, not for how long.
    pub thinking: bool,
    /// The stream's message ID, to join the events of one call.
    #[serde(skip)]
    pub id: Option<String>,
}

/// A run's input, split into the fixed context and the history.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Split {
    /// The first turn's input: system prompt, tool definitions and task.
    pub fixed_context: u64,
    /// The tool definitions' tokens: `fixed_context` less the driver's own context
    /// with no tools. Off by the task prompt's difference from the baseline's, tens of
    /// tokens. `None` when the baseline was not measured.
    pub tool_def_tokens: Option<u64>,
    /// `turns × fixed_context`: the fixed context, sent once per turn.
    pub fixed_tokens: u64,
    /// The rest of the input: earlier replies and tool results, re-sent each turn.
    pub history_tokens: u64,
    /// `fixed_tokens` over all input, from 0 to 1.
    pub fixed_share: f64,
    /// Tokens the tool results added to the context, each counted once. Each turn's
    /// growth less what the turn before it wrote. See [`added`].
    pub tool_result_tokens: u64,
    /// The growth of the turns that read an image. An upper bound on image tokens,
    /// since the stream does not count them apart.
    pub image_turn_tokens: u64,
    /// Input plus output, per turn.
    pub tokens_per_turn: u64,
}

impl Split {
    /// Splits these turns. `base` is the driver's context with no tools. `out` is the
    /// run's output split, which says what each turn wrote.
    pub fn of(turns: &[Turn], base: Option<u64>, out: &OutputSplit) -> Self {
        let Some(first) = turns.first() else {
            return Self::default();
        };
        let fixed = first.usage.input();
        let input: u64 = turns.iter().map(|t| t.usage.input()).sum();
        let output: u64 = turns.iter().map(|t| t.usage.output).sum();
        let fixed_tokens = fixed * turns.len() as u64;
        let image_turn_tokens = turns
            .windows(2)
            .filter(|pair| pair[1].images > 0)
            .map(|pair| pair[1].usage.input().saturating_sub(pair[0].usage.input()))
            .sum();
        Self {
            fixed_context: fixed,
            tool_def_tokens: base.map(|b| fixed.saturating_sub(b)),
            fixed_tokens,
            history_tokens: input.saturating_sub(fixed_tokens),
            fixed_share: if input == 0 {
                0.0
            } else {
                fixed_tokens as f64 / input as f64
            },
            tool_result_tokens: added(turns, out).iter().sum(),
            image_turn_tokens,
            tokens_per_turn: (input + output) / turns.len() as u64,
        }
    }
}

/// The tokens the tool results of each turn added to the next turn's input: entry `i`
/// is turn `i + 1`'s input less turn `i`'s, less what turn `i` wrote. One entry fewer
/// than there are turns.
///
/// What a turn wrote comes from `out`, not from the turn's streamed `output`, which the
/// stream reports before the call ends and so runs low. Taking that low figure would
/// count part of each script as tool result.
pub fn added(turns: &[Turn], out: &OutputSplit) -> Vec<u64> {
    let thought = turns.iter().filter(|t| t.thinking).count() as u64;
    turns
        .windows(2)
        .map(|pair| {
            let grew = pair[1].usage.input().saturating_sub(pair[0].usage.input());
            grew.saturating_sub(out.written(&pair[0], thought))
        })
        .collect()
}

/// A run's output tokens by what the model wrote: thinking, tool inputs (the scripts,
/// in code mode) and text.
///
/// The total is exact, from the final result. Thinking is exact when the driver reports
/// it. The rest splits between tool inputs and text by their bytes in the stream, so
/// those two are estimates that add up exactly.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OutputSplit {
    /// Thinking tokens. 0 when not reported.
    pub thinking: u64,
    /// Whether the driver reported `thinking`.
    pub thinking_reported: bool,
    /// Tool input tokens, an estimate.
    pub tool_input: u64,
    /// Text tokens, an estimate.
    pub text: u64,
    /// Output tokens per byte of tool input and text, measured on this run.
    pub tokens_per_byte: f64,
}

impl OutputSplit {
    /// Splits `output`, the run's exact total, of which `thinking` was thinking.
    pub fn of(turns: &[Turn], output: u64, thinking: Option<u64>) -> Self {
        let think = thinking.unwrap_or(0).min(output);
        let rest = output - think;
        let tool_bytes: usize = turns.iter().map(|t| t.tool_input_bytes).sum();
        let text_bytes: usize = turns.iter().map(|t| t.text_bytes).sum();
        let bytes = (tool_bytes + text_bytes) as f64;
        let tool_input = if bytes == 0.0 {
            0
        } else {
            (rest as f64 * tool_bytes as f64 / bytes).round() as u64
        };
        Self {
            thinking: think,
            thinking_reported: thinking.is_some(),
            tool_input,
            text: rest - tool_input,
            tokens_per_byte: if bytes == 0.0 {
                0.0
            } else {
                rest as f64 / bytes
            },
        }
    }

    /// The tokens `turn` wrote that later turns read back: its tool inputs and text,
    /// and an even share of the thinking over the `thought` turns that thought.
    pub fn written(&self, turn: &Turn, thought: u64) -> u64 {
        let bytes = (turn.tool_input_bytes + turn.text_bytes) as f64;
        let thinking = if turn.thinking && thought > 0 {
            self.thinking / thought
        } else {
            0
        };
        (bytes * self.tokens_per_byte).round() as u64 + thinking
    }

    /// Adds another split to this one. `tokens_per_byte` is left as it is.
    pub fn add(&mut self, other: &Self) {
        self.thinking += other.thinking;
        self.thinking_reported |= other.thinking_reported;
        self.tool_input += other.tool_input;
        self.text += other.text;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn turn(fresh: u64, read: u64, write: u64, output: u64, images: u32) -> Turn {
        Turn {
            usage: Usage {
                fresh,
                cache_read: read,
                cache_write: write,
                output,
                ..Usage::default()
            },
            images,
            ..Turn::default()
        }
    }

    #[test]
    fn reads_api_usage() {
        let u = Usage::from_json(&json!({
            "input_tokens": 2, "cache_creation_input_tokens": 201,
            "cache_read_input_tokens": 8425, "output_tokens": 32,
            "cache_creation": {"ephemeral_5m_input_tokens": 0, "ephemeral_1h_input_tokens": 201}
        }));
        assert_eq!((u.fresh, u.cache_read, u.cache_write), (2, 8425, 201));
        assert_eq!((u.cache_write_1h, u.output), (201, 32));
        assert_eq!((u.input(), u.total()), (8628, 8660));
    }

    #[test]
    fn splits_fixed_context_from_history() {
        // 1000 fixed, then 550 more (50 reply, 500 result), then 350 (50 reply, 300 screenshot).
        let mut turns = [
            turn(2, 0, 998, 50, 0),
            turn(2, 1000, 548, 50, 0),
            turn(2, 1550, 348, 10, 1),
        ];
        for t in &mut turns {
            t.tool_input_bytes = 100;
        }
        turns[2].tool_input_bytes = 20;
        // 110 output tokens over 220 bytes: 50 tokens a turn for the first two.
        let out = OutputSplit::of(&turns, 110, None);
        let s = Split::of(&turns, Some(400), &out);
        assert_eq!(s.fixed_context, 1000);
        assert_eq!(s.tool_def_tokens, Some(600));
        assert_eq!(s.fixed_tokens, 3000);
        assert_eq!(s.history_tokens, 550 + 900);
        assert!((s.fixed_share - 3000.0 / 4450.0).abs() < 1e-9);
        assert_eq!(s.tool_result_tokens, 500 + 300);
        assert_eq!(s.image_turn_tokens, 350);
        assert_eq!(s.tokens_per_turn, (4450 + 110) / 3);
    }

    #[test]
    fn an_empty_run_splits_to_nothing() {
        let out = OutputSplit::default();
        assert_eq!(Split::of(&[], Some(1), &out), Split::default());
        assert_eq!(
            Split::of(&[turn(0, 0, 5, 1, 0)], None, &out).tool_def_tokens,
            None
        );
    }

    #[test]
    fn a_script_is_not_counted_as_tool_result() {
        // The first turn writes a 900 byte script, 300 tokens, but the stream reports
        // its output as 8. Its 100 token result arrives with it in the next turn's input.
        let mut first = turn(2, 0, 998, 8, 0);
        first.tool_input_bytes = 900;
        first.thinking = true;
        let mut last = turn(2, 1000, 448, 40, 0);
        last.text_bytes = 120;
        let turns = [first, last];
        // 390 tokens in all: 50 thinking, 340 over 1020 bytes.
        let out = OutputSplit::of(&turns, 390, Some(50));
        assert_eq!((out.thinking, out.tool_input, out.text), (50, 300, 40));
        assert!(out.thinking_reported);
        // 450 growth less 300 script and 50 thinking.
        assert_eq!(added(&turns, &out), [100]);
        assert_eq!(Split::of(&turns, None, &out).tool_result_tokens, 100);
    }

    #[test]
    fn output_without_bytes_or_thinking_splits_to_text() {
        let out = OutputSplit::of(&[turn(0, 0, 5, 7, 0)], 7, None);
        assert_eq!((out.thinking, out.tool_input, out.text), (0, 0, 7));
        assert!(!out.thinking_reported);
    }
}
