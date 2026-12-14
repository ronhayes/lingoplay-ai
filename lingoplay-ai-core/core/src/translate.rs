//! English → target-language translation engines (Arabic and the other languages in `langs`).
//!
//! - local:  OPUS-MT en→ar (Helsinki-NLP, ONNX export by Xenova) run on the CPU with ONNX Runtime. Free, offline.
//! - deepl / azure / google / libre: their REST translation APIs (free tiers available).
//! - claude: the Claude Messages API (raw HTTP; there is no official Rust SDK).
//! - openai: ChatGPT, the OpenAI Responses API (raw HTTP). Same prompt and tags as claude.
//!
//! Output is a list of segments `(text, colour)` so highlighted English words can keep their colour.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, anyhow, bail};
#[cfg(feature = "offline")]
use ort::session::Session;
#[cfg(feature = "offline")]
use ort::value::Tensor;
use serde_json::{Value, json};
#[cfg(feature = "offline")]
use tokenizers::Tokenizer;

use crate::config::Config;

pub type Segments = Vec<(String, Option<String>)>;

// ------------------------------------------------------------------------------------- local model

#[cfg(feature = "offline")]
const MODEL_FILES: [&str; 4] =
    ["onnx/encoder_model_quantized.onnx", "onnx/decoder_model_quantized.onnx", "tokenizer.json", "config.json"];

/// Each offline model at a fixed version (its commit), and the SHA-256 of the files it downloads
/// (in `MODEL_FILES` order): a download is what was tested, or it isn't used. From the Hugging
/// Face API; every language with a `local` model has one.
#[cfg(feature = "offline")]
const PINNED: [(&str, &str, &[&str]); 9] = [
    ("Xenova/opus-mt-en-ar", "034a684356c19021a187cda4d7f823298b913921", &["53c354d87ced44b39085fe8a46a25f09ea4578d442dbce9663f3977228f8a04e", "94e6bdf90866151787d014b7b77be0adb0f036418ee04d235ec01238aa8426b9"]),
    ("Xenova/opus-mt-en-hi", "7aad72006a1588a9c3485ed6203aed99eebbc872", &["3045cd6eaf06db96cff853204d6f0ffeb0c5af238a4f5a87a19fcaa94f7493c4", "f563f658721046b17aa3f3ec33d12efdb1497c962876ff7d7a5ca513f6b49f4e"]),
    ("Xenova/opus-mt-en-id", "b3b41f654c2fb3286d007dee1da7b0f47fd27d82", &["9bfc9cf0f400f86ec11da24b2f56380fcfabab17fb2dbcf7bb4c1754b7076e24", "d46dea5d13bec5ed7552baa5c0917e0d3dfa32e14fb7f09eae534c50d0cfb42f"]),
    ("Xenova/opus-mt-en-vi", "30bcd461c0d7338ad106b36314d3eedc2d4e998c", &["dfcd7a32be3fdd21cbcf5d354520d626f1768fd6e205ca62a6a11a4641d31f36", "cde3e02aaca72cfaf2267f6c31c4dcc1b323d769bf90c273f2a1c1d56198ddba"]),
    ("Xenova/opus-mt-en-uk", "e6ca587292984b343fd829b6430ed55858496525", &["234c3738c258b3b7c913452a4ab6203b1a24f459355af8ef563dd4d94792d087", "60881867e00ee1c5ef5fb79cde3a52e5d76437199731cd6896b1cd948bb3ea29"]),
    ("Xenova/opus-mt-en-nl", "c3a0541231a7329b4492809fc2bd7ab7d2ceb0bc", &["0febb990f8ca8ed9fd3e0017dfcb55ec5293999f20ead81d2bb4370e9e3120ff", "e9d1474106c1bdf8aaf236eb7ace8a29edf6fee655c583132f521e5b63ccbf97"]),
    ("Xenova/opus-mt-en-ro", "3d816891778276930df2a45cbfb70689b3fe8981", &["843d42689aeba847c71e88863d9d6fbba43cac21d115f375e90afc9922ceadc6", "750ae52709f955bc95aec9cf7a4ea3d9e5525fc164e58b36a3a6424bfafd921f"]),
    ("Xenova/opus-mt-en-cs", "ed163ca109a93297e2f055eb3397bd33230141ad", &["5ca546c92abb310fc14e5dcfc421252a83b1595ca91d117cac9afda7ab7d7c38", "d6b2a757e26d10cc8f1a290174ab6655c623eeb11bdf71bdf44429f30a1cc164"]),
    // NLLB-200 (Persian): both ONNX files, the tokenizer and the config are checked.
    ("Xenova/nllb-200-distilled-600M", "261c31d1a5732c67cdd16d80e8d6088507c7ccea", &[
        "5cde664eacba07a62f198857ec6c06e09572b1ebb77c8137f1fa99ac604a3a28",
        "ddea619b640379609719becf91a488c5e6ce4c4b2052efbb5388edaed465a552",
        "8ac789ad7dabea44d41537822d48c516ba358374c51813e2cba78c006e150c94",
        "52f035acb54ac80e5ef7fe78d6967f8ddf8e8799f078d1a92a2c8168d8ff4a20",
    ]),
];

#[cfg(feature = "offline")]
/// The SHA-256 of a file, in hex.
fn file_sha256(path: &Path) -> Result<String> {
    use sha2::Digest as _;
    let mut h = sha2::Sha256::new();
    std::io::copy(&mut std::fs::File::open(path)?, &mut h)?;
    Ok(format!("{:x}", h.finalize()))
}

#[cfg(feature = "offline")]
/// Download one model file at the pinned commit into `path` (through `path.part`, which a cut-off
/// download goes on from next time), checking its SHA-256 when it has one. `status` hears how far
/// along it is, every couple of seconds (the Persian model is ~900 MB).
fn download_model_file(
    http: &reqwest::blocking::Client,
    repo: &str,
    rev: &str,
    f: &str,
    path: &Path,
    sha: Option<&str>,
    status: &dyn Fn(String),
) -> Result<()> {
    use std::io::{Read as _, Write as _};
    let part = path.with_extension("part");
    let have = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    let mut req = http.get(format!("https://huggingface.co/{repo}/resolve/{rev}/{f}")).timeout(Duration::from_secs(1800));
    // (a part goes on only when the whole file can be checked at the end: a cut-off small file
    // without a hash is fetched again instead of appended to)
    if have > 0 && sha.is_some() {
        req = req.header(reqwest::header::RANGE, format!("bytes={have}-"));
    }
    let mut resp = req.send().with_context(|| format!("download {f}"))?;
    let status_code = resp.status();
    if status_code == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
        // (the part is whole already: checked below)
    } else {
        let mut resp_ok = resp.error_for_status_ref().map(|_| ()).with_context(|| format!("download {f}"));
        if resp_ok.is_ok() {
            // 206: the rest, after what's there; 200: the whole file again
            let append = status_code == reqwest::StatusCode::PARTIAL_CONTENT;
            let mut file = std::fs::OpenOptions::new().create(true).write(true).append(append).truncate(!append).open(&part)?;
            let total = if append { have + resp.content_length().unwrap_or(0) } else { resp.content_length().unwrap_or(0) };
            let mb = |b: u64| b as f64 / (1024.0 * 1024.0);
            let mut done = if append { have } else { 0 };
            let mut said = Instant::now() - Duration::from_secs(5);
            let mut buf = vec![0u8; 256 * 1024];
            resp_ok = (|| -> Result<()> {
                loop {
                    let n = resp.read(&mut buf).with_context(|| format!("download {f}"))?;
                    if n == 0 {
                        break;
                    }
                    file.write_all(&buf[..n])?;
                    done += n as u64;
                    if said.elapsed() >= Duration::from_secs(2) {
                        said = Instant::now();
                        status(if total > 0 {
                            format!(
                                "Downloading the free translation model: {f} {:.0}% ({:.0} / {:.0} MB)",
                                100.0 * done as f64 / total as f64,
                                mb(done),
                                mb(total)
                            )
                        } else {
                            format!("Downloading the free translation model: {f} ({:.0} MB)", mb(done))
                        });
                    }
                }
                Ok(())
            })();
            file.flush()?;
            file.sync_all()?;
        }
        resp_ok?;
    }
    if let Some(want) = sha {
        if file_sha256(&part)? != want {
            let _ = std::fs::remove_file(&part);
            bail!("download {f}: the file isn't the one expected (it will be downloaded again)");
        }
    }
    std::fs::rename(&part, path)?;
    Ok(())
}

#[cfg(feature = "offline")]
/// ONNX Runtime allows one environment per process; create it once and keep it for the app's lifetime.
fn ort_env() -> Result<&'static ort::environment::Environment> {
    static ENV: std::sync::OnceLock<ort::environment::Environment> = std::sync::OnceLock::new();
    if let Some(e) = ENV.get() {
        return Ok(e);
    }
    let env = ort::init().with_name("vi-translator").build()?;
    Ok(ENV.get_or_init(|| env))
}

#[cfg(feature = "offline")]
pub struct OpusMt {
    tok: Tokenizer,
    /// target-language token some models need first (">>ara<<", ">>vie<<")
    prefix_id: Option<u32>,
    /// padding = the decoder's start token; end of sentence
    pad_id: i64,
    eos_id: i64,
    enc: Session,
    dec: Session,
}

#[cfg(feature = "offline")]
impl OpusMt {
    /// Loads the model for `lang`, downloading it first (~110 MB, once) if it is missing.
    pub fn load(dir: &Path, lang: &crate::langs::Lang, http: &reqwest::blocking::Client, status: &dyn Fn(String)) -> Result<Self> {
        let repo = lang.local.ok_or_else(|| {
            anyhow!("There is no free offline model for {}: choose another translation service in the Translator tab.", lang.name)
        })?;
        let (rev, sums) = PINNED.iter().find(|p| p.0 == repo).map(|p| (p.1, p.2)).ok_or_else(|| anyhow!("no fixed version of {repo}"))?;
        for (i, f) in MODEL_FILES.iter().enumerate() {
            let path = dir.join(f);
            // (files already here were downloaded before: used as they are)
            if path.exists() {
                continue;
            }
            status(format!("Downloading the free translation model: {f} ..."));
            std::fs::create_dir_all(path.parent().unwrap())?;
            download_model_file(http, repo, rev, f, &path, sums.get(i).copied(), status)?;
        }
        status("Loading the translation model ...".into());
        // This export has an empty "Precompiled" normalizer, which the Rust tokenizer rejects; drop it.
        let mut json: Value = serde_json::from_slice(&std::fs::read(dir.join("tokenizer.json"))?)?;
        if json["normalizer"]["type"] == "Precompiled" && json["normalizer"]["precompiled_charsmap"].is_null() {
            json["normalizer"] = Value::Null;
        }
        let tok = Tokenizer::from_bytes(serde_json::to_vec(&json)?).map_err(|e| anyhow!("tokenizer: {e}"))?;
        // multi-language models need their target token first (en→ar: ">>ara<<")
        let prefix_id = [">>ara<<", ">>vie<<"].iter().find_map(|t| tok.token_to_id(t));
        let conf: Value = serde_json::from_slice(&std::fs::read(dir.join("config.json"))?)?;
        let pad_id = conf["decoder_start_token_id"].as_i64().or(conf["pad_token_id"].as_i64()).context("model config: no start token")?;
        let eos_id = conf["eos_token_id"].as_i64().unwrap_or(0);
        let env = ort_env()?;
        let enc = Session::builder(env)?.commit_from_file(dir.join(MODEL_FILES[0]))?;
        let dec = Session::builder(env)?.commit_from_file(dir.join(MODEL_FILES[1]))?;
        Ok(Self { tok, prefix_id, pad_id, eos_id, enc, dec })
    }

    pub fn translate(&mut self, text: &str) -> Result<String> {
        // (the target-language token, when the model needs one, is added by id so it isn't split)
        let encoding = self.tok.encode(text, true).map_err(|e| anyhow!("{e}"))?;
        let ids: Vec<i64> =
            self.prefix_id.map(|p| p as i64).into_iter().chain(encoding.get_ids().iter().map(|&i| i as i64)).collect();
        let n = ids.len();
        let mask = vec![1i64; n];

        let (d, hidden) = {
            let out = self.enc.run(ort::inputs![
                "input_ids" => Tensor::from_array(([1usize, n], ids))?,
                "attention_mask" => Tensor::from_array(([1usize, n], mask.clone()))?,
            ])?;
            let (shape, data) = out["last_hidden_state"].try_extract_tensor::<f32>()?;
            (shape[2] as usize, data.to_vec())
        };

        // Greedy decoding (no KV cache; subtitle lines are short).
        let (pad, eos) = (self.pad_id, self.eos_id);
        let mut out_ids = vec![pad];
        for _ in 0..(n * 3).max(32).min(200) {
            let m = out_ids.len();
            let next = {
                let out = self.dec.run(ort::inputs![
                    "input_ids" => Tensor::from_array(([1usize, m], out_ids.clone()))?,
                    "encoder_hidden_states" => Tensor::from_array(([1usize, n, d], hidden.clone()))?,
                    "encoder_attention_mask" => Tensor::from_array(([1usize, n], mask.clone()))?,
                ])?;
                let (shape, logits) = out["logits"].try_extract_tensor::<f32>()?;
                let v = shape[2] as usize;
                let last = &logits[(m - 1) * v..m * v];
                let mut best = (0usize, f32::MIN);
                for (i, &l) in last.iter().enumerate() {
                    if i as i64 != pad && l > best.1 {
                        best = (i, l);
                    }
                }
                best.0 as i64
            };
            if next == eos {
                break;
            }
            out_ids.push(next);
        }
        let ids: Vec<u32> = out_ids[1..].iter().map(|&i| i as u32).collect();
        Ok(self.tok.decode(&ids, true).map_err(|e| anyhow!("{e}"))?.trim().to_string())
    }
}

#[cfg(feature = "offline")]
/// NLLB-200 (Meta, via Xenova's ONNX export): a multilingual model covering 200 languages,
/// including Persian, which OPUS-MT has no build for. Used only for `fa` (Persian) for now.
pub struct NllbMt {
    tok: Tokenizer,
    tgt_lang_id: i64,
    pad_id: i64,
    eos_id: i64,
    enc: Session,
    dec: Session,
}

#[cfg(feature = "offline")]
impl NllbMt {
    pub fn load(dir: &Path, lang: &crate::langs::Lang, http: &reqwest::blocking::Client, status: &dyn Fn(String)) -> Result<Self> {
        let repo = lang.local.ok_or_else(|| {
            anyhow!("There is no free offline model for {}: choose another translation service in the Translator tab.", lang.name)
        })?;
        let (rev, sums) =
            PINNED.iter().find(|p| p.0 == repo).map(|p| (p.1, p.2)).ok_or_else(|| anyhow!("no fixed version of {repo}"))?;
        for (i, f) in MODEL_FILES.iter().enumerate() {
            let path = dir.join(f);
            // (files already here were downloaded before: used as they are)
            if path.exists() {
                continue;
            }
            status(format!("Downloading the free translation model: {f} ..."));
            std::fs::create_dir_all(path.parent().unwrap())?;
            download_model_file(http, repo, rev, f, &path, sums.get(i).copied(), status)?;
        }
        status("Loading the translation model ...".into());
        // (as for the OPUS exports: an empty "Precompiled" normalizer, which the Rust tokenizer rejects)
        let mut json: Value = serde_json::from_slice(&std::fs::read(dir.join("tokenizer.json"))?)?;
        if json["normalizer"]["type"] == "Precompiled" && json["normalizer"]["precompiled_charsmap"].is_null() {
            json["normalizer"] = Value::Null;
        }
        let tok = Tokenizer::from_bytes(serde_json::to_vec(&json)?).map_err(|e| anyhow!("tokenizer: {e}"))?;
        let src_lang_id = tok.token_to_id("eng_Latn").ok_or_else(|| anyhow!("NLLB tokenizer: no eng_Latn token"))?;
        debug_assert!(src_lang_id > 0); // (the post-processor writes it in front of every line)
        let tgt_lang_id = tok.token_to_id("pes_Arab").ok_or_else(|| anyhow!("NLLB tokenizer: no pes_Arab token"))? as i64;
        let conf: Value = serde_json::from_slice(&std::fs::read(dir.join("config.json"))?)?;
        let pad_id = conf["pad_token_id"].as_i64().unwrap_or(1);
        let eos_id = conf["eos_token_id"].as_i64().unwrap_or(2);
        let env = ort_env()?;
        let enc = Session::builder(env)?.commit_from_file(dir.join(MODEL_FILES[0]))?;
        let dec = Session::builder(env)?.commit_from_file(dir.join(MODEL_FILES[1]))?;
        if std::env::var_os("VI_TRANSLATOR_DEBUG").is_some() {
            let names = |s: &Session, io: bool| {
                if io {
                    s.inputs().iter().map(|i| i.name().to_string()).collect::<Vec<_>>()
                } else {
                    s.outputs().iter().map(|o| o.name().to_string()).collect::<Vec<_>>()
                }
            };
            eprintln!("[nllb] encoder in {:?} out {:?}", names(&enc, true), names(&enc, false));
            eprintln!("[nllb] decoder in {:?} out {:?}", names(&dec, true), names(&dec, false));
        }
        Ok(Self { tok, tgt_lang_id, pad_id, eos_id, enc, dec })
    }

    /// Greedy decoding from `start` (the decoder's first tokens); the ids after them.
    fn greedy(&mut self, hidden: &[f32], d: usize, mask: &[i64], n: usize, start: &[i64]) -> Result<Vec<i64>> {
        let mut out_ids: Vec<i64> = start.to_vec();
        for _ in 0..(n * 3).max(32).min(200) {
            let m = out_ids.len();
            let next = {
                let out = self.dec.run(ort::inputs![
                    "input_ids" => Tensor::from_array(([1usize, m], out_ids.clone()))?,
                    "encoder_hidden_states" => Tensor::from_array(([1usize, n, d], hidden.to_vec()))?,
                    "encoder_attention_mask" => Tensor::from_array(([1usize, n], mask.to_vec()))?,
                ])?;
                let (shape, logits) = out["logits"].try_extract_tensor::<f32>()?;
                let v = shape[2] as usize;
                let last = &logits[(m - 1) * v..m * v];
                let mut best = (0usize, f32::MIN);
                for (i, &l) in last.iter().enumerate() {
                    if i as i64 != self.pad_id && l > best.1 {
                        best = (i, l);
                    }
                }
                best.0 as i64
            };
            if next == self.eos_id {
                break;
            }
            out_ids.push(next);
        }
        Ok(out_ids)
    }

    pub fn translate(&mut self, text: &str) -> Result<String> {
        let encoding = self.tok.encode(text, true).map_err(|e| anyhow!("{e}"))?;
        // (the tokenizer's post-processor already puts the source language token (eng_Latn) first
        // and </s> last: adding one by hand made the model repeat words)
        let ids: Vec<i64> = encoding.get_ids().iter().map(|&i| i as i64).collect();
        let n = ids.len();
        let mask = vec![1i64; n];

        let (d, hidden) = {
            let out = self.enc.run(ort::inputs![
                "input_ids" => Tensor::from_array(([1usize, n], ids.clone()))?,
                "attention_mask" => Tensor::from_array(([1usize, n], mask.clone()))?,
            ])?;
            let (shape, data) = out["last_hidden_state"].try_extract_tensor::<f32>()?;
            (shape[2] as usize, data.to_vec())
        };

        // (the decoder starts on <eos> — the model's decoder_start_token_id — and the target
        // language comes after it: starting on the language token alone makes it repeat one word)
        let start = [self.eos_id, self.tgt_lang_id];
        let out_ids = self.greedy(&hidden, d, &mask, n, &start)?;
        if std::env::var_os("VI_TRANSLATOR_DEBUG").is_some() {
            eprintln!("[nllb] {text:?} -> {out_ids:?}");
        }
        let ids: Vec<u32> = out_ids[start.len()..].iter().map(|&i| i as u32).collect();
        let out = self.tok.decode(&ids, true).map_err(|e| anyhow!("{e}"))?;
        // (NLLB was trained on subtitles and often opens a line with a dialogue dash: "-برو")
        Ok(out.trim().trim_start_matches(['-', '–', '—']).trim_start().to_string())
    }
}

#[cfg(feature = "offline")]
pub enum LocalMt {
    Opus(OpusMt),
    Nllb(NllbMt),
}

#[cfg(feature = "offline")]
impl LocalMt {
    pub fn load(dir: &Path, lang: &crate::langs::Lang, http: &reqwest::blocking::Client, status: &dyn Fn(String)) -> Result<Self> {
        let repo = lang.local.unwrap_or("");
        if repo.contains("nllb") {
            Ok(LocalMt::Nllb(NllbMt::load(dir, lang, http, status)?))
        } else {
            Ok(LocalMt::Opus(OpusMt::load(dir, lang, http, status)?))
        }
    }

    pub fn translate(&mut self, text: &str) -> Result<String> {
        match self {
            LocalMt::Opus(m) => m.translate(text),
            LocalMt::Nllb(m) => m.translate(text),
        }
    }
}

/// Whether this build has the free offline translator (the phone apps and the Intel Mac app don't:
/// ONNX Runtime is big, and has no Intel Mac build). Without it "local" means the reviewed
/// translations only.
pub const HAS_OFFLINE: bool = cfg!(feature = "offline");

/// This build has no offline translator (the phone apps leave it out: the ONNX Runtime it needs is
/// big). Choosing "local" says so.
#[cfg(not(feature = "offline"))]
pub struct LocalMt;

#[cfg(not(feature = "offline"))]
impl LocalMt {
    pub fn load(_dir: &Path, _lang: &crate::langs::Lang, _http: &reqwest::blocking::Client, _status: &dyn Fn(String)) -> Result<Self> {
        bail!("The free offline translator is not part of this app: choose another translation service.")
    }

    pub fn translate(&mut self, _text: &str) -> Result<String> {
        bail!("no offline translator in this build")
    }
}

/// True when a translation into a language not written in Latin letters (`native`: its own name)
/// has two or more English words the English line didn't have: an answer in English, not a translation.
/// Names and terms kept from the line (GTA+, Vice City) are in it, so they don't count.
fn english_leak(line: &str, out: &str, native: &str) -> bool {
    if native.chars().any(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    // A verbatim echo of the English line contains no "new" words at all, so the rule below
    // cannot see it. This is the most common way an English answer reaches Persian subtitles.
    let normalized = |t: &str| t.trim().to_ascii_lowercase();
    if !out.trim().is_empty() && normalized(line) == normalized(out) {
        return true;
    }
    let words = |t: &str| -> Vec<String> {
        t.split(|c: char| !c.is_ascii_alphabetic()).filter(|w| w.len() >= 2).map(|w| w.to_ascii_lowercase()).collect()
    };
    let have: std::collections::HashSet<String> = words(line).into_iter().collect();
    words(out).iter().filter(|w| !have.contains(*w)).count() >= 2
}

/// Standalone game identifiers such as TSS are valid; Latin sentences are not Persian dialogue.
pub(crate) fn persian_dialogue_missing(out: &str) -> bool {
    if out.chars().any(|c| ('\u{0600}'..='\u{06ff}').contains(&c) && c.is_alphabetic()) {
        return false;
    }
    let mut words = out.split(|c: char| !c.is_ascii_alphabetic()).filter(|w| !w.is_empty());
    words.next().is_some_and(|w| w.bytes().any(|b| b.is_ascii_lowercase()) || words.next().is_some())
}

#[test]
fn persian_dialogue_rejects_english_with_changed_punctuation() {
    assert!(persian_dialogue_missing("Keep moving»."));
    assert!(!persian_dialogue_missing("به TSS برو"));
    assert!(!persian_dialogue_missing("TSS"));
}

/// True when a translation has far more letters than the line (3× and 12 more): made up, not translated.
/// A translation runs about as long as its English, give or take; names kept as they are count alike.
fn made_up(line: &str, out: &str) -> bool {
    let letters = |t: &str| t.chars().filter(|c| c.is_alphanumeric()).count();
    letters(out) > 3 * letters(line) + 12
}

// ------------------------------------------------------------------------------------- translator

const DIALECTS: [(&str, &str); 4] = [
    ("msa", "Modern Standard Arabic (الفصحى), natural and readable, not stiff"),
    ("egyptian", "Egyptian Arabic dialect (اللهجة المصرية)"),
    ("gulf", "Gulf Arabic dialect (اللهجة الخليجية)"),
    ("levantine", "Levantine Arabic dialect (اللهجة الشامية)"),
];

const PERSIAN_STYLES: [(&str, &str); 3] = [
    (
        "natural",
        "Natural, fluent colloquial Persian (فارسی محاوره‌ای و روان) suitable for video games. Use natural spoken Persian idioms instead of literal/robotic phrasing, and always use proper Persian half-space (نیم‌فاصله / ZWNJ, e.g. «می‌خوام», «نمی‌دونم»).",
    ),
    (
        "cinematic",
        "Standard Persian (فارسی معیار): clear, expressive, natural, with proper Persian half-space (نیم‌فاصله / ZWNJ).",
    ),
    (
        "formal",
        "Formal, accurate Persian (فارسی رسمی و دقیق) suitable for menus, UI, and narration, with proper Persian half-space (نیم‌فاصله / ZWNJ).",
    ),
];

/// Normalize Arabic Yeh/Kaf into Persian ی/ک for clean Persian subtitle output.
fn persian_normalize(s: &str) -> String {
    s.replace('ي', "ی").replace('ك', "ک")
}

/// Resolve the Anthropic Messages API URL from an optional custom base URL.
pub fn claude_messages_url(base: &str) -> String {
    let b = base.trim().trim_end_matches('/');
    if b.is_empty() {
        return "https://api.anthropic.com/v1/messages".into();
    }
    if b.ends_with("/messages") {
        b.to_string()
    } else if b.ends_with("/v1") {
        format!("{b}/messages")
    } else {
        format!("{b}/v1/messages")
    }
}

/// Resolve the OpenAI-compatible Chat Completions URL from an optional custom base URL.
pub fn openai_chat_url(base: &str) -> String {
    let b = base.trim().trim_end_matches('/');
    if b.is_empty() {
        return "https://api.openai.com/v1/chat/completions".into();
    }
    if b.ends_with("/chat/completions") {
        b.to_string()
    } else if b.ends_with("/v1") || b.ends_with("/v1beta/openai") || b.ends_with("/openai") {
        format!("{b}/chat/completions")
    } else {
        format!("{b}/v1/chat/completions")
    }
}

/// The endpoint, key and model for the OpenAI-compatible engines. A custom endpoint must name
/// its server explicitly, and is never sent a key over plain HTTP off this machine: an endpoint
/// the player typed in is trusted for what it is, not guessed at.
fn openai_settings(cfg: &Config) -> anyhow::Result<(&str, &str, &str)> {
    if cfg.engine == "custom" {
        let base = cfg.custom_base_url.trim();
        if base.is_empty() {
            anyhow::bail!("برای سرویس سفارشی، آدرس API را وارد کنید.");
        }
        // Fail before a request is built: a malformed or unsafe address is a settings error.
        checked_api_url(&openai_chat_url(base))?;
        let model = if cfg.custom_model.trim().is_empty() { "gpt-4o-mini" } else { cfg.custom_model.trim() };
        return Ok((base, cfg.custom_key.trim(), model));
    }
    if cfg.engine == "ollama" {
        let model = if cfg.ollama_model.trim().is_empty() { "qwen2.5:7b" } else { cfg.ollama_model.trim() };
        return Ok((cfg.ollama_url.as_str(), "", model));
    }
    let model = if cfg.openai_model.trim().is_empty() { "gpt-4o-mini" } else { cfg.openai_model.trim() };
    Ok((cfg.openai_base_url.as_str(), cfg.openai_key.trim(), model))
}

/// True for a host that is this machine: `localhost`, a loopback IP, or `[::1]`.
fn loopback_host(host: Option<&str>) -> bool {
    let Some(host) = host else { return false };
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    // An IPv6 host arrives in brackets ("[::1]").
    let bare = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')).unwrap_or(host);
    bare.parse::<std::net::IpAddr>().map(|ip| ip.is_loopback()).unwrap_or(false)
}

/// A parsed API endpoint that a credential may be sent to: HTTPS, or plain HTTP only for an
/// explicit loopback host. Embedded credentials, fragments, odd schemes and malformed hosts
/// are refused: `http://localhost.example.com` is a remote host, not a local one.
fn checked_api_url(raw: &str) -> anyhow::Result<reqwest::Url> {
    let url = reqwest::Url::parse(raw.trim()).map_err(|_| anyhow!("آدرس API معتبر نیست."))?;
    if !url.username().is_empty() || url.password().is_some() {
        bail!("آدرس API نباید نام کاربری یا رمز داشته باشد.");
    }
    if url.fragment().is_some() {
        bail!("آدرس API نباید بخش # داشته باشد.");
    }
    match url.scheme() {
        "https" => {}
        "http" if loopback_host(url.host_str()) => {}
        "http" => bail!("برای سرویس راه دور، آدرس HTTPS لازم است."),
        _ => bail!("فقط آدرس‌های http یا https پشتیبانی می‌شوند."),
    }
    Ok(url)
}

/// True when a parsed URL points to a local server (Ollama, LM Studio, vLLM) that needs no key.
fn is_loopback(url: &reqwest::Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none()
        && loopback_host(url.host_str())
}

/// Only the same scheme, host and port may receive a redirect from an authenticated call.
fn redirect_allowed(origin: &reqwest::Url, next: &reqwest::Url) -> bool {
    origin.scheme() == next.scheme()
        && origin.host_str().map(str::to_ascii_lowercase) == next.host_str().map(str::to_ascii_lowercase)
        && origin.port_or_known_default() == next.port_or_known_default()
}

/// Redirects for authenticated provider calls: only the same scheme, host and port are followed.
///
/// reqwest strips `Authorization`/`Cookie` on cross-origin redirects, but not custom
/// authentication headers (`x-api-key`, `X-goog-api-key`, `Ocp-Apim-Subscription-Key`), and a
/// 307/308 repeats the body (subtitle text and prompts). A provider that redirects elsewhere
/// therefore gets an error instead of the request.
fn api_redirect(attempt: reqwest::redirect::Attempt<'_>) -> reqwest::redirect::Action {
    if attempt.previous().len() > 5 {
        return attempt.error("too many redirects");
    }
    let Some(origin) = attempt.previous().first() else {
        return attempt.error("redirect without origin");
    };
    if redirect_allowed(origin, attempt.url()) { attempt.follow() } else { attempt.error("cross-origin redirect blocked") }
}

/// Extract text from an OpenAI Chat Completions (or Responses API) JSON reply.
fn openai_chat_text(v: &Value) -> Option<String> {
    if let Some(choices) = v["choices"].as_array() {
        if let Some(first) = choices.first() {
            let msg = &first["message"];
            if !msg["refusal"].is_null() && msg["content"].as_str().unwrap_or("").is_empty() {
                return None;
            }
            if let Some(s) = msg["content"].as_str() {
                return Some(s.to_string());
            }
            if let Some(parts) = msg["content"].as_array() {
                let joined: String = parts.iter().filter_map(|p| p["text"].as_str()).collect();
                if !joined.is_empty() {
                    return Some(joined);
                }
            }
        }
    }
    openai_text(v)
}

/// USD per million tokens (input, output) for the cost counter.
fn claude_price(model: &str) -> (f64, f64) {
    match model {
        m if m.starts_with("claude-haiku-5-5") => (0.10, 0.50),
        m if m.starts_with("claude-sonnet-5-5") => (2.0, 10.0),
        m if m.starts_with("claude-opus-5-5") => (4.0, 20.0),
        m if m.contains("haiku") => (0.80, 4.00),
        m if m.contains("sonnet") => (3.0, 15.0),
        m if m.contains("opus") => (15.0, 75.0),
        _ => (0.0, 0.0),
    }
}

/// USD per million tokens (input, output) for OpenAI's models (standard tier, November 2026).
fn openai_price(model: &str) -> (f64, f64) {
    match model {
        "gpt-6-luna" => (0.10, 0.50),
        "gpt-6.1-terra" => (1.0, 5.0),
        "gpt-6.2-sol" => (2.0, 10.0),
        m if m.contains("gpt-4o-mini") || m.contains("gpt-4.1-mini") || m.contains("gpt-4.1-nano") => (0.15, 0.60),
        m if m.contains("gpt-4o") || m.contains("gpt-4.1") => (2.50, 10.0),
        m if m.contains("deepseek") => (0.27, 1.10),
        m if m.contains("gemini") && m.contains("flash") => (0.15, 0.60),
        m if m.contains("haiku") => (0.80, 4.00),
        m if m.contains("sonnet") => (3.0, 15.0),
        _ => (0.0, 0.0),
    }
}

/// The text of an OpenAI Responses API answer: its messages' `output_text` parts. None for a refusal.
fn openai_text(v: &Value) -> Option<String> {
    let parts: Vec<&Value> = v["output"]
        .as_array()
        .map(|items| items.iter().filter(|i| i["type"] == "message").filter_map(|i| i["content"].as_array()).flatten().collect())
        .unwrap_or_default();
    if parts.iter().any(|p| p["type"] == "refusal") {
        return None;
    }
    Some(parts.iter().filter(|p| p["type"] == "output_text").filter_map(|p| p["text"].as_str()).collect())
}

/// The translators that are language models (one prompt with tags, a cost per line).
pub fn is_llm(engine: &str) -> bool {
    matches!(engine, "claude" | "openai" | "custom")
}

pub struct Translator {
    // two clients: model downloads need cross-host redirects (Hugging Face → CDN), authenticated
    // provider calls must never follow one.
    http: reqwest::blocking::Client,
    api: reqwest::blocking::Client,
    model_dir: PathBuf,
    local: Option<LocalMt>,
    cache: HashMap<String, Segments>,
    /// insertion order for the bounded translation cache (oldest first)
    cache_order: VecDeque<String>,
    /// Arabic words for a highlighted English phrase (see `recolor`)
    phrase_words: HashMap<String, Vec<String>>,
    /// target language the local model, phrase words and context are for
    lang: String,
    history: VecDeque<(String, String)>,
    pub cost_usd: f64,
    pub lines: u64,
    /// the offline model failed to download or load, when and why: not tried again on every line
    local_failed: Option<(Instant, String)>,
}

const TRANSLATION_CACHE: usize = 4096;
static CACHE_HITS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static CACHE_MISSES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Cache counters for diagnostics: no content, no telemetry.
pub fn cache_stats() -> serde_json::Value {
    use std::sync::atomic::Ordering;
    serde_json::json!({
        "translation_hits": CACHE_HITS.load(Ordering::Relaxed),
        "translation_misses": CACHE_MISSES.load(Ordering::Relaxed),
        "translation_limit": TRANSLATION_CACHE,
    })
}

impl Translator {
    /// A cached translation; a hit moves to the newest end (LRU).
    fn cache_get(&mut self, key: &str) -> Option<Segments> {
        use std::sync::atomic::Ordering;
        let found = match self.cache.get(key).cloned() {
            Some(v) => {
                CACHE_HITS.fetch_add(1, Ordering::Relaxed);
                v
            }
            None => {
                CACHE_MISSES.fetch_add(1, Ordering::Relaxed);
                return None;
            }
        };
        if let Some(pos) = self.cache_order.iter().position(|k| k == key) {
            self.cache_order.remove(pos);
            self.cache_order.push_back(key.to_string());
        }
        Some(found)
    }

    /// A translated line in the bounded cache; the oldest entry is evicted past the cap.
    fn cache_put(&mut self, key: String, segs: Segments) {
        if let Some(pos) = self.cache_order.iter().position(|k| k == &key) {
            self.cache_order.remove(pos);
        }
        self.cache_order.push_back(key.clone());
        self.cache.insert(key, segs);
        while self.cache_order.len() > TRANSLATION_CACHE {
            if let Some(old) = self.cache_order.pop_front() {
                self.cache.remove(&old);
            }
        }
    }
    pub fn new(model_dir: PathBuf) -> Self {
        let http = crate::net::http_client()
            .user_agent("vi-translator/0.1")
            // One subtitle line must never hold the single translation queue for 40 s. Heavy
            // calls (glossary/vision) override this explicitly; live lines fail fast instead.
            .timeout(Duration::from_secs(12))
            .build()
            .expect("http client");
        let api = crate::net::http_client()
            .user_agent("vi-translator/0.1")
            // A provider call carries a key and private subtitle text: a redirect to another
            // origin must never take them along (see `api_redirect`).
            .redirect(reqwest::redirect::Policy::custom(api_redirect))
            .timeout(Duration::from_secs(12))
            .build()
            .expect("api client");
        Self { http, api, model_dir, local: None, cache: HashMap::new(), cache_order: VecDeque::new(), phrase_words: HashMap::new(), lang: String::new(), history: VecDeque::new(), cost_usd: 0.0, lines: 0, local_failed: None }
    }

    /// `line` may contain button-icon placeholders "⟦n⟧" (see `ocr::text_with_icons`); `icons[n-1]` is
    /// the icon image. The icons come back as segments `("", Some("icon:<png data url>"))`.
    /// Translate a game line. Names and terms that must stay as they are (GTA+, GTA$500,000,
    /// web addresses …) go through as "[1]", "[2]" — the one form the local model never changes —
    /// and are put back afterwards.
    pub fn translate(
        &mut self,
        cfg: &Config,
        line: &str,
        phrases: &[(String, String)],
        icons: &[String],
        status: &dyn Fn(String),
    ) -> Result<Segments> {
        // another target language: its own model, word lists and context
        if self.lang != cfg.target_lang {
            self.lang = cfg.target_lang.clone();
            self.local = None;
            self.local_failed = None;
            self.phrase_words.clear();
            self.history.clear();
        }
        let (protected, terms) = protect_terms(line);
        // Nothing to translate: an empty read (OCR found no text) or only punctuation. The offline
        // model makes a whole sentence out of nothing ("فکر"), which would then be drawn over the game.
        if !line.chars().any(|c| c.is_alphabetic()) {
            let kept = line.trim();
            if kept.is_empty() {
                return Ok(Vec::new());
            }
            return Ok(vec![(line.to_string(), None)]);
        }
        // nothing but kept terms ("GTA+"): nothing to translate
        let rest: String = protected.chars().filter(|c| c.is_alphabetic()).collect();
        if !terms.is_empty() && rest.is_empty() {
            return Ok(vec![(format!("\u{2066}{line}\u{2069}"), None)]);
        }
        let mut segs = self.translate_inner(cfg, &protected, phrases, icons, status)?;
        // (the phrasebook's hand-written lines carry no colours, and the translator may have missed one)
        segs = self.recolor(cfg, segs, phrases, status);
        if !terms.is_empty() {
            const AR_DIGITS: [char; 10] = ['٠', '١', '٢', '٣', '٤', '٥', '٦', '٧', '٨', '٩'];
            for seg in segs.iter_mut() {
                for (i, t) in terms.iter().enumerate() {
                    let n = (i + 1).to_string();
                    let an: String = n.chars().map(|c| AR_DIGITS[c.to_digit(10).unwrap_or(0) as usize]).collect();
                    // the model may answer in Arabic digits, and right-to-left text can flip the brackets
                    // (inside an invisible left-to-right isolate, so right-to-left text can't turn
                    // "GTA+" into "+GTA")
                    let kept = format!("\u{2066}{t}\u{2069}");
                    for form in [format!("[{n}]"), format!("]{n}["), format!("[{an}]"), format!("]{an}[")] {
                        seg.0 = seg.0.replace(&form, &kept);
                    }
                }
            }
        }
        let segs = polite(&cfg.target_lang, segs);
        let lang = crate::langs::get(&cfg.target_lang);
        let out: String = segs.iter().map(|s| s.0.as_str()).collect();
        // "English (Original)" output is intentional passthrough/debug output.
        if cfg.target_lang != "en" {
            // An answer in English instead (a model's note on a licence plate or a jumble of letters: "the
            // line can't be translated") is never drawn over the game.
            if english_leak(line, &out, lang.native) {
                bail!("the translation came back in English, not shown: {out}");
            }
        }
        // The offline model makes up a whole sentence for a few stray letters (a licence plate's edge
        // read as "I.JGO" -> a heading about an anti-corruption expert group): far longer than the line.
        if cfg.engine == "local" && cfg.target_lang != "en" && made_up(line, &out) {
            bail!("the translation is far longer than the line, not shown: {out}");
        }
        Ok(segs)
    }

    fn translate_inner(
        &mut self,
        cfg: &Config,
        line: &str,
        phrases: &[(String, String)],
        icons: &[String],
        status: &dyn Fn(String),
    ) -> Result<Segments> {
        if crate::langs::is_english_output(&cfg.target_lang) {
            let segs = passthrough_icon_segments(line, icons);
            self.lines += 1;
            return Ok(segs);
        }
        // Slang machine translators mistake for a name ("C'mon" -> "سيد (كومون)"): give them plain words.
        let expanded = expand_slang(line);
        let line = expanded.as_str();
        let icon_sig: usize = icons.iter().map(|i| i.len()).sum();
        let model_tag = match cfg.engine.as_str() {
            "claude" => cfg.claude_model.as_str(),
            "openai" => cfg.openai_model.as_str(),
            "custom" => cfg.custom_model.as_str(),
            "ollama" => cfg.ollama_model.as_str(),
            _ => "",
        };
        let style_tag = if cfg.target_lang == "fa" { cfg.persian_style.as_str() } else { cfg.dialect.as_str() };
        let key = format!("{}\u{1}{model_tag}\u{1}{}\u{1}{style_tag}\u{1}{}\u{1}{}\u{1}{}\u{1}{:?}\u{1}{icon_sig}", cfg.engine, cfg.target_lang, cfg.profile, cfg.active_glossary.len(), line, phrases);
        if let Some(s) = self.cache_get(&key) {
            return Ok(s);
        }
        // The game's common instructions: exact, hand-written translations from its layout update.
        if let Some(segs) = crate::phrasebook::find(&cfg.game(), &cfg.target_lang, line, icons) {
            self.lines += 1;
            self.cache_put(key, segs.clone());
            return Ok(segs);
        }
        // Farsisaz GTA 6 enhancements are applied via profile system in Config::normalize()
        // When "gta6_farsisaz" profile is active, its glossary, ai_context, and tone
        // are automatically copied to active_glossary, active_ai_context, persian_style
        let segs = if cfg.engine == "claude" {
            self.claude(cfg, line, phrases, icons)?
        } else if cfg.engine == "openai" || cfg.engine == "ollama" || cfg.engine == "custom" {
            self.openai(cfg, line, phrases, icons)?
        } else {
            // Machine translators can't be trusted to keep markers, so translate the line without
            // the icons and put each icon back after the Arabic for the English word before it.
            let (plain, anchors) = icon_anchors(line, icons.len());
            let arabic = cfg.target_lang == "ar";
            // One batch: the line, plus each highlighted phrase in a few forms ("bank" alone is
            // ambiguous, "the bank" isn't) so we can find which Arabic words to colour.
            let mut batch = vec![plain.clone()];
            let mut groups = Vec::new();
            for (phrase, color) in phrases {
                let bare = phrase.trim_matches(|c: char| " .,!?;:\"'".contains(c)).to_string();
                let variants: Vec<String> = {
                    let mut v = vec![phrase.clone(), bare.clone(), format!("the {bare}")];
                    v.dedup();
                    v
                };
                groups.push((batch.len(), variants.len(), color.clone()));
                batch.extend(variants);
            }
            // The offline model translates one sentence well and a paragraph badly (a menu's help text: it
            // drifts and invents, even Bible verses): several sentences go one by one, in the same batch.
            let parts = if cfg.engine == "local" && icons.is_empty() && phrases.is_empty() { sentences(&plain) } else { Vec::new() };
            let (out, sentence) = if parts.len() > 1 {
                let out = self.mt_batch(cfg, &parts, status)?;
                let joined = out.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
                (out, joined)
            } else {
                let out = self.mt_batch(cfg, &batch, status)?;
                let first = out.first().cloned().unwrap_or_default();
                (out, first)
            };
            let mut targets: Vec<(Vec<String>, String)> = Vec::new();
            for (start, len, color) in groups {
                let words = out[start..start + len]
                    .iter()
                    .flat_map(|t| t.split_whitespace().map(ar_norm).collect::<Vec<_>>())
                    .filter(|w| !w.is_empty())
                    .collect();
                targets.push((words, color));
            }
            let segs = color_tokens(&sentence, &targets);
            if icons.is_empty() {
                segs
            } else {
                // Anchor words that aren't known button verbs: translate them alone to find them.
                let unknown: Vec<String> =
                    anchors.iter().filter_map(|a| a.prev.clone()).filter(|w| !arabic || verb_stems(w).is_none()).collect();
                let found = if unknown.is_empty() { Vec::new() } else { self.mt_batch(cfg, &unknown, status)? };
                let lookup: HashMap<String, Vec<String>> = unknown
                    .into_iter()
                    .zip(found)
                    .map(|(en, ar)| (en, ar.split_whitespace().map(ar_norm).filter(|w| !w.is_empty()).collect()))
                    .collect();
                place_icons(segs, &anchors, icons, &lookup, arabic)
            }
        };
        self.lines += 1;
        self.cache_put(key, segs.clone());
        Ok(segs)
    }

    /// Colour the game's highlighted words ("Go to <green>Lamar</green>") in an Arabic line that has
    /// no colours: a line from memory saved before (or without) its highlight was
    /// seen, or a hand-written phrasebook line. Each phrase is translated on its own (a few forms,
    /// cached) and the matching Arabic words take its colour. Anything that fails leaves the line
    /// as it was.
    pub fn recolor(&mut self, cfg: &Config, segs: Segments, phrases: &[(String, String)], status: &dyn Fn(String)) -> Segments {
        let has_color = segs.iter().any(|s| s.1.as_deref().is_some_and(|c| !c.starts_with("icon:")));
        if phrases.is_empty() || has_color || is_llm(&cfg.engine) {
            return segs;
        }
        let mut targets: Vec<(Vec<String>, String)> = Vec::new();
        for (phrase, color) in phrases {
            let bare = phrase.trim_matches(|c: char| " .,!?;:\"'".contains(c)).to_string();
            if bare.is_empty() {
                continue;
            }
            let words = match self.phrase_words.get(&bare.to_lowercase()) {
                Some(w) => w.clone(),
                None => {
                    let mut variants = vec![bare.clone(), format!("the {bare}")];
                    if *phrase != bare {
                        variants.push(phrase.clone());
                    }
                    let Ok(out) = self.mt_batch(cfg, &variants, status) else { return segs };
                    let w: Vec<String> =
                        out.iter().flat_map(|t| t.split_whitespace().map(ar_norm).collect::<Vec<_>>()).filter(|w| !w.is_empty()).collect();
                    self.phrase_words.insert(bare.to_lowercase(), w.clone());
                    if self.phrase_words.len() > 2048 {
                        // colour lookup only; dropping the whole small map is cheap and bounded
                        self.phrase_words.clear();
                    }
                    w
                }
            };
            if !words.is_empty() {
                targets.push((words, color.clone()));
            }
        }
        if targets.is_empty() {
            return segs;
        }
        let mut out: Segments = Vec::new();
        for (text, c) in segs {
            if c.is_some() || text.trim().is_empty() {
                out.push((text, c));
                continue;
            }
            // keep the spaces around this piece (an icon may sit on either side)
            if text.starts_with(char::is_whitespace) {
                out.push((" ".into(), None));
            }
            out.extend(color_tokens(&text, &targets));
            if text.ends_with(char::is_whitespace) {
                out.push((" ".into(), None));
            }
        }
        out
    }

    pub fn stats(&self, cfg: &Config) -> String {
        if is_llm(&cfg.engine) {
            format!("{} lines, ${:.4}", self.lines, self.cost_usd)
        } else {
            format!("{} lines", self.lines)
        }
    }

    fn mt_batch(&mut self, cfg: &Config, texts: &[String], status: &dyn Fn(String)) -> Result<Vec<String>> {
        match cfg.engine.as_str() {
            "local" => {
                if self.local.is_none() {
                    // (a download that failed is tried again after a while, not on every line)
                    const RETRY: Duration = Duration::from_secs(180);
                    if let Some((at, err)) = &self.local_failed {
                        let waited = at.elapsed();
                        if waited < RETRY {
                            bail!("{err} (trying again in {} s)", (RETRY - waited).as_secs() + 1);
                        }
                    }
                    let lang = crate::langs::get(&cfg.target_lang);
                    // (Arabic's model stays where it always was; the others get their own folder)
                    let dir = if lang.code == "ar" { self.model_dir.clone() } else { self.model_dir.join(lang.code) };
                    match LocalMt::load(&dir, lang, &self.http, status) {
                        Ok(mt) => {
                            self.local = Some(mt);
                            self.local_failed = None;
                        }
                        Err(e) => {
                            if lang.local.is_some() {
                                self.local_failed = Some((Instant::now(), format!("{e:#}")));
                            }
                            return Err(e);
                        }
                    }
                    status("Free local translator ready.".into());
                }
                let mt = self.local.as_mut().unwrap();
                texts.iter().map(|t| mt.translate(t)).collect()
            }
            "deepl" => {
                need(&cfg.deepl_key, "DeepL API key")?;
                let host = if cfg.deepl_key.ends_with(":fx") { "api-free.deepl.com" } else { "api.deepl.com" };
                let v = self.post_json(
                    self.api
                        .post(format!("https://{host}/v2/translate"))
                        .header("Authorization", format!("DeepL-Auth-Key {}", cfg.deepl_key))
                        .json(&json!({ "text": texts, "source_lang": "EN", "target_lang": crate::langs::get(&cfg.target_lang).deepl })),
                )?;
                strings(&v["translations"], |t| t["text"].as_str())
            }
            "azure" => {
                need(&cfg.azure_key, "Azure Translator key")?;
                let mut req = self
                    .api
                    .post(format!(
                        "https://api.cognitive.microsofttranslator.com/translate?api-version=3.0&from=en&to={}",
                        crate::langs::get(&cfg.target_lang).azure
                    ))
                    .header("Ocp-Apim-Subscription-Key", &cfg.azure_key);
                if !cfg.azure_region.trim().is_empty() {
                    req = req.header("Ocp-Apim-Subscription-Region", cfg.azure_region.trim());
                }
                let body: Vec<Value> = texts.iter().map(|t| json!({ "Text": t })).collect();
                let v = self.post_json(req.json(&body))?;
                strings(&v, |t| t["translations"][0]["text"].as_str())
            }
            "google" => {
                need(&cfg.google_key, "Google Cloud API key")?;
                let v = self.post_json(
                    self.api
                        .post("https://translation.googleapis.com/language/translate/v2")
                        .header("X-goog-api-key", &cfg.google_key)
                        .json(&json!({ "q": texts, "source": "en", "target": crate::langs::get(&cfg.target_lang).google, "format": "text" })),
                )?;
                strings(&v["data"]["translations"], |t| t["translatedText"].as_str())
            }
            "libre" => {
                need(&cfg.libre_url, "LibreTranslate URL")?;
                let mut body = json!({ "q": texts, "source": "en", "target": crate::langs::get(&cfg.target_lang).libre, "format": "text" });
                if !cfg.libre_key.is_empty() {
                    body["api_key"] = json!(cfg.libre_key);
                }
                let url = checked_api_url(&format!("{}/translate", cfg.libre_url.trim_end_matches('/')))?;
                let v = self.post_json(self.api.post(url).json(&body))?;
                match &v["translatedText"] {
                    Value::Array(_) => strings(&v["translatedText"], |t| t.as_str()),
                    Value::String(s) => Ok(vec![s.clone()]),
                    _ => bail!("Unexpected LibreTranslate reply"),
                }
            }
            other => bail!("Unknown translator \"{other}\""),
        }
    }

    /// Only transient gateway/rate-limit answers are worth another request; a 4xx bug in the
    /// request or a 500 from the provider would just stall the subtitle queue again.
    fn is_retryable_status(code: reqwest::StatusCode) -> bool {
        matches!(code.as_u16(), 429 | 502 | 503 | 504)
    }

    /// Backoff grows so a struggling provider is not hammered twice in 350 ms.
    fn retry_backoff_ms(attempt: usize) -> u64 {
        350u64 << attempt.min(3)
    }

    /// A locally generated category for a failed provider call.
    ///
    /// Provider replies are never copied: they can echo the request (subtitle text and
    /// prompts), carry tokens, and are attacker-controlled when a custom base URL is
    /// configured. The status code plus this fixed text is all the UI or logs ever see.
    fn provider_error_category(code: reqwest::StatusCode) -> &'static str {
        match code.as_u16() {
            400 => "درخواست نامعتبر بود.",
            401 => "کلید API پذیرفته نشد.",
            403 => "دسترسی به سرویس رد شد.",
            404 => "آدرس یا مدل پیدا نشد.",
            408 => "سرویس به‌موقع پاسخ نداد.",
            409 => "درخواست با وضعیت سرویس تعارض داشت.",
            413 => "متن برای این سرویس بیش از حد بزرگ بود.",
            422 => "سرویس محتوای درخواست را نپذیرفت.",
            429 => "سهمیه یا محدودیت نرخ درخواست.",
            500..=599 => "خطای داخلی سرویس ترجمه.",
            _ => "درخواست ترجمه ناموفق بود.",
        }
    }

    fn post_json(&self, req: reqwest::blocking::RequestBuilder) -> Result<Value> {
        let mut first = Some(req);
        let mut retry = first.as_ref().and_then(|r| r.try_clone());
        let send_once = |r: reqwest::blocking::RequestBuilder| -> Result<(reqwest::StatusCode, String)> {
            let resp = r.send().context("network error")?;
            let code = resp.status();
            let text = resp.text().unwrap_or_default();
            Ok((code, text))
        };
        let mut attempt = 0usize;
        let (code, text) = loop {
            let r = if attempt == 0 {
                first.take().ok_or_else(|| anyhow!("request already sent"))?
            } else {
                retry.take().ok_or_else(|| anyhow!("request cannot be retried"))?
            };
            let result = send_once(r);
            let try_again = match &result {
                Ok((c, _)) => attempt == 0 && Self::is_retryable_status(*c),
                Err(_) => attempt == 0,
            };
            if try_again {
                std::thread::sleep(Duration::from_millis(Self::retry_backoff_ms(attempt)));
                attempt += 1;
                continue;
            }
            break result?;
        };
        if !code.is_success() {
            bail!("HTTP {code}: {}", Self::provider_error_category(code));
        }
        Ok(serde_json::from_str(&text)?)
    }

    /// The prompt both language models get: the system text, the user text (earlier lines for
    /// context, then the new line with its highlighted words as <c1>…</c1> and icons as <b1/>), and
    /// each highlight's colour by its number.
    fn llm_prompt(&self, cfg: &Config, line: &str, phrases: &[(String, String)], icons: &[String]) -> (String, String, HashMap<String, String>) {
        let lang = crate::langs::get(&cfg.target_lang);
        let target = if lang.code == "ar" {
            DIALECTS.iter().find(|d| d.0 == cfg.dialect).unwrap_or(&DIALECTS[0]).1.to_string()
        } else if lang.code == "fa" {
            PERSIAN_STYLES.iter().find(|d| d.0 == cfg.persian_style).unwrap_or(&PERSIAN_STYLES[0]).1.to_string()
        } else {
            format!("{} ({}), natural and readable", lang.name, lang.native)
        };
        let name = lang.name;
        let extra = if lang.code == "fa" {
            "\nPersian localization rules (critical for natural game & movie subtitles):\n\
             - Write vivid, idiomatic spoken Persian like a top Persian dubbing/subtitling studio — NEVER translate word-for-word.\n\
             - Avoid literal translations of filler words: e.g. \"man\"/\"bro\"/\"dude\" -> \"رفیق\", \"داداش\", \"بابا\" or omit when natural (NEVER stiff \"مرد\" in casual speech unless dramatic/literal).\n\
             - Use natural Persian sentence order for game prompts: \"Press <b1/> to X\" -> \"برای X، <b1/> رو فشار بده\" / \"Hold <b1/> to X\" -> \"برای X، <b1/> رو نگه دار\".\n\
             - Use Persian letters ی and ک (never Arabic ي/ك) and proper half-space (نیم‌فاصله) in می‌روم، نمی‌دونم، خونه‌ها.\n\
             Examples:\n\
             - \"Press <b1/> to look at the turbine.\" -> \"برای نگاه کردن به توربین، <b1/> رو فشار بده.\"\n\
             - \"No, no, hey! Hey, back off, man!\" -> \"نه، نه، هی! هی، عقب وایسا رفیق!\"\n\
             - \"Cover me, I'm moving up!\" -> \"هوامو داشته باش، دارم میرم جلو!\"\n\
             - \"I don't think anybody's arguing with you about that at this point.\" -> \"فکر نکنم دیگه الان کسی سر این موضوع باهات بحثی داشته باشه.\""
        } else {
            ""
        };
        let mut system = format!(
            "You translate English video-game and movie/video text (subtitles, dialogue, and on-screen instructions) into {name} for viewers reading live.\n\
             Target language: {target}.\n\
             Rules:\n\
             - Output ONLY the {name} translation of the NEW line. No quotes, notes, explanations or English.\n\
             - Keep it concise and natural enough to read in 2-3 seconds; preserve meaning, emotion and tone over literal wording.\n\
             - Translate slang, jokes and insults naturally (tone down only the most graphic slurs).\n\
             - The line came from OCR and may have small typos; silently fix obvious ones.\n\
             - Use earlier lines only as context; never re-translate them.\n\
             - Words wrapped in tags like <c1>...</c1> are highlighted on screen. Wrap the {name} words that\n\
               translate them in the same tag (same number). Never add tags that weren't in the input.\n\
             - Tags like <b1/> are controller button icons (e.g. the X or triangle button). Put each one where it\n\
               belongs in the {name} sentence. Keep every icon tag exactly once.{extra}"
        );
        if !cfg.active_ai_context.trim().is_empty() {
            system.push_str("\nTitle context: ");
            system.push_str(cfg.active_ai_context.trim());
        }
        if !cfg.active_glossary.is_empty() {
            system.push_str("\nOfficial glossary for this title (always use these exact names/terms when they appear):");
            for (en, tr) in cfg.active_glossary.iter().take(60) {
                let (en, tr) = (en.trim(), tr.trim());
                if !en.is_empty() && !tr.is_empty() {
                    system.push_str(&format!("\n- {en} => {tr}"));
                }
            }
        }
        // Tag the highlighted phrases: "Go to the <c1>bank</c1>."
        let mut tagged = line.to_string();
        for n in (1..=icons.len()).rev() {
            tagged = tagged.replace(&crate::ocr::icon_token(n), &format!("<b{n}/>"));
        }
        let mut colors = HashMap::new();
        let mut pos = 0;
        for (i, (phrase, color)) in phrases.iter().enumerate() {
            if let Some(at) = tagged[pos..].find(phrase.as_str()).map(|a| a + pos) {
                let n = i + 1;
                let wrapped = format!("<c{n}>{phrase}</c{n}>");
                tagged.replace_range(at..at + phrase.len(), &wrapped);
                pos = at + wrapped.len();
                colors.insert(n.to_string(), color.clone());
            }
        }
        let code_up = lang.code.to_ascii_uppercase();
        let context: Vec<String> = self.history.iter().map(|(en, tr)| format!("EN: {en}\n{code_up}: {tr}")).collect();
        let prompt = if context.is_empty() {
            format!("NEW line:\n{tagged}")
        } else {
            format!("Earlier lines:\n{}\n\nNEW line:\n{tagged}", context.join("\n"))
        };
        (system, prompt, colors)
    }

    fn claude(&mut self, cfg: &Config, line: &str, phrases: &[(String, String)], icons: &[String]) -> Result<Segments> {
        let url = checked_api_url(&claude_messages_url(&cfg.claude_base_url))?;
        if !is_loopback(&url) {
            need(&cfg.claude_key, "Anthropic API key")?;
        }
        let (system, prompt, colors) = self.llm_prompt(cfg, line, phrases, icons);
        let model = if cfg.claude_model.trim().is_empty() { "claude-haiku-4-5" } else { cfg.claude_model.trim() };
        let body = json!({
            "model": model,
            "max_tokens": 512,
            "temperature": 0.2,
            "system": system,
            "messages": [{ "role": "user", "content": prompt }],
        });
        let req = self
            .api
            .post(url)
            .header("x-api-key", cfg.claude_key.trim())
            .header("Authorization", format!("Bearer {}", cfg.claude_key.trim()))
            .header("anthropic-version", "2023-06-01");
        let v = self.post_json(req.json(&body))?;

        let (pin, pout) = claude_price(model);
        let usage = &v["usage"];
        self.cost_usd += (usage["input_tokens"].as_f64().unwrap_or(0.0) * pin
            + usage["output_tokens"].as_f64().unwrap_or(0.0) * pout)
            / 1e6;
        if v["stop_reason"] == "refusal" {
            return Ok(Vec::new());
        }
        let raw: String = v["content"]
            .as_array()
            .map(|blocks| blocks.iter().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect())
            .unwrap_or_default();
        let out = if cfg.target_lang == "fa" { persian_normalize(&raw) } else { raw };
        Ok(self.llm_reply(&out, &colors, icons, line))
    }

    /// OpenAI and OpenAI-compatible APIs (ChatGPT, DeepSeek, OpenRouter, Groq, AvalAI, GapGPT, Ollama/LM Studio).
    fn openai(&mut self, cfg: &Config, line: &str, phrases: &[(String, String)], icons: &[String]) -> Result<Segments> {
        let (base_url, key, model) = openai_settings(cfg)?;
        let url = checked_api_url(&openai_chat_url(base_url))?;
        if !is_loopback(&url) {
            need(key, "API key")?;
        }
        let (system, prompt, colors) = self.llm_prompt(cfg, line, phrases, icons);
        let body = json!({
            "model": model,
            "messages": [
                { "role": "system", "content": system },
                { "role": "user", "content": prompt },
            ],
            "max_tokens": 512,
            "temperature": 0.2,
        });
        let mut req = self.api.post(url);
        if !key.is_empty() {
            req = req.bearer_auth(key);
        }
        let v = self.post_json(req.json(&body))?;

        // Only the official OpenAI service has a price list here: a custom or local endpoint is
        // never billed against OpenAI's rates.
        if cfg.engine == "openai" {
            let (pin, pout) = openai_price(model);
            let usage = &v["usage"];
            let in_tok = usage["prompt_tokens"].as_f64().or_else(|| usage["input_tokens"].as_f64()).unwrap_or(0.0);
            let out_tok = usage["completion_tokens"].as_f64().or_else(|| usage["output_tokens"].as_f64()).unwrap_or(0.0);
            self.cost_usd += (in_tok * pin + out_tok * pout) / 1e6;
        }
        let Some(raw) = openai_chat_text(&v) else { return Ok(Vec::new()) };
        let out = if cfg.target_lang == "fa" { persian_normalize(&raw) } else { raw };
        Ok(self.llm_reply(&out, &colors, icons, line))
    }

    /// Snapshots with Claude or OpenAI-compatible Vision models: the whole picture (a JPEG, base64) and
    /// the text blocks the app read on it (number, English), in one request.
    pub fn picture(&mut self, cfg: &Config, jpeg_b64: &str, blocks: &[(usize, String)]) -> Result<HashMap<usize, String>> {
        let lang = crate::langs::get(&cfg.target_lang);
        let target = if lang.code == "ar" {
            DIALECTS.iter().find(|d| d.0 == cfg.dialect).unwrap_or(&DIALECTS[0]).1.to_string()
        } else if lang.code == "fa" {
            PERSIAN_STYLES.iter().find(|d| d.0 == cfg.persian_style).unwrap_or(&PERSIAN_STYLES[0]).1.to_string()
        } else {
            format!("{} ({}), natural and readable", lang.name, lang.native)
        };
        let name = lang.name;
        let mut system = format!(
            "You translate the text on a game or video screenshot into {name}, like a translated photo.\n\
             Target language: {target}.\n\
             You get the screenshot and a numbered list of the text blocks an OCR read on it, top to bottom.\n\
             Rules:\n\
             - Answer ONLY a JSON object: {{\"1\": \"translation\", \"2\": \"translation\", ...}}, one entry per block number.\n\
             - The OCR may have misread letters: use the picture to read each block correctly, then translate it.\n\
             - Use the whole screen as context (a menu, a map, a phone, a mission briefing, movie scene) for the right words.\n\
             - Keep names of people, places, brands, vehicles and numbers as they are.\n\
             - Menu items, tabs and buttons stay short; sentences read naturally.\n\
             - A block that is not real text (OCR noise, a logo) gets an empty string."
        );
        if !cfg.active_ai_context.trim().is_empty() {
            system.push_str("\nTitle context: ");
            system.push_str(cfg.active_ai_context.trim());
        }
        if !cfg.active_glossary.is_empty() {
            system.push_str("\nOfficial glossary for this title:");
            for (en, tr) in cfg.active_glossary.iter().take(60) {
                let (en, tr) = (en.trim(), tr.trim());
                if !en.is_empty() && !tr.is_empty() {
                    system.push_str(&format!("\n- {en} => {tr}"));
                }
            }
        }
        let list: Vec<String> = blocks.iter().map(|(n, en)| format!("{n}: {en}")).collect();
        let prompt = format!("Text blocks:\n{}", list.join("\n"));
        let text = if cfg.engine == "openai" || cfg.engine == "ollama" || cfg.engine == "custom" {
            let (base_url, key, model) = openai_settings(cfg)?;
            let url = checked_api_url(&openai_chat_url(base_url))?;
            if !is_loopback(&url) {
                need(key, "API key")?;
            }
            let body = json!({
                "model": model,
                "messages": [
                    { "role": "system", "content": system },
                    { "role": "user", "content": [
                        { "type": "image_url", "image_url": { "url": format!("data:image/jpeg;base64,{jpeg_b64}") } },
                        { "type": "text", "text": prompt },
                    ]},
                ],
                "max_tokens": 4096,
                "temperature": 0.2,
            });
            let mut req = self.api.post(url);
            if !key.is_empty() {
                req = req.bearer_auth(key);
            }
            let v = self.post_json(req.json(&body))?;
            if cfg.engine == "openai" {
                let (pin, pout) = openai_price(model);
                let in_tok = v["usage"]["prompt_tokens"].as_f64().or_else(|| v["usage"]["input_tokens"].as_f64()).unwrap_or(0.0);
                let out_tok = v["usage"]["completion_tokens"].as_f64().or_else(|| v["usage"]["output_tokens"].as_f64()).unwrap_or(0.0);
                self.cost_usd += (in_tok * pin + out_tok * pout) / 1e6;
            }
            openai_chat_text(&v).unwrap_or_default()
        } else {
            let url = checked_api_url(&claude_messages_url(&cfg.claude_base_url))?;
            if !is_loopback(&url) {
                need(&cfg.claude_key, "Anthropic API key")?;
            }
            let model = if cfg.claude_model.trim().is_empty() { "claude-haiku-4-5" } else { cfg.claude_model.trim() };
            let body = json!({
                "model": model,
                "max_tokens": 4096,
                "temperature": 0.2,
                "system": system,
                "messages": [{ "role": "user", "content": [
                    { "type": "image", "source": { "type": "base64", "media_type": "image/jpeg", "data": jpeg_b64 } },
                    { "type": "text", "text": prompt },
                ]}],
            });
            let req = self
                .api
                .post(url)
                .header("x-api-key", cfg.claude_key.trim())
            .header("Authorization", format!("Bearer {}", cfg.claude_key.trim()))
                .header("anthropic-version", "2023-06-01");
            let v = self.post_json(req.json(&body))?;
            let (pin, pout) = claude_price(model);
            self.cost_usd += (v["usage"]["input_tokens"].as_f64().unwrap_or(0.0) * pin + v["usage"]["output_tokens"].as_f64().unwrap_or(0.0) * pout) / 1e6;
            if v["stop_reason"] == "refusal" {
                bail!("the model declined to translate this picture");
            }
            v["content"].as_array().map(|b| b.iter().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect()).unwrap_or_default()
        };
        // the JSON object in the answer (a model may wrap it in a code fence)
        let (a, b) = (text.find('{'), text.rfind('}'));
        let Some(obj) = a.zip(b).filter(|(a, b)| a < b).map(|(a, b)| &text[a..=b]) else {
            bail!("the answer had no translations");
        };
        let v: Value = serde_json::from_str(obj).context("the answer wasn't valid JSON")?;
        Ok(v.as_object().map(|m| m.iter().filter_map(|(k, v)| Some((k.trim().parse().ok()?, v.as_str()?.trim().to_string()))).collect()).unwrap_or_default())
    }

    /// Snapshots with Gemini's image model ("Nano Banana"): the picture goes to Google with an instruction
    /// to put every bit of its text in the target language, keeping everything else as it is, and comes
    /// back redrawn (the Interactions API).
    /// Ask the configured AI model (Claude or OpenAI-compatible) to build a smart profile for a game,
    /// movie or series title: returns `(detected_tone, context_summary, Vec<(english_term, target_translation)>)`.
    pub fn generate_profile_glossary(&mut self, cfg: &Config, title: &str, provider: &str) -> Result<(String, String, Vec<(String, String)>)> {
        let title = title.trim();
        if title.is_empty() {
            bail!("Enter a game, movie, or series name first.");
        }
        let lang = crate::langs::get(&cfg.target_lang);
        let style_desc = if lang.code == "fa" {
            PERSIAN_STYLES.iter().find(|d| d.0 == cfg.persian_style).unwrap_or(&PERSIAN_STYLES[0]).1.to_string()
        } else if lang.code == "ar" {
            DIALECTS.iter().find(|d| d.0 == cfg.dialect).unwrap_or(&DIALECTS[0]).1.to_string()
        } else {
            format!("{} ({}), natural and readable", lang.name, lang.native)
        };
        let system = format!(
            "You are a professional video-game localization lead preparing a translation bible for \"{title}\" into {name} ({native}).\n\
             Target style: {style_desc}.\n\
             Return ONLY a valid JSON object with this exact shape (no markdown, no extra text):\n\
             {{\"tone\": \"natural\" | \"cinematic\" | \"formal\", \"context\": \"1-2 concise sentences describing the setting, genre, and dialogue tone for live subtitle translation\", \"glossary\": [[\"English term, character name, location, faction, or signature slang\", \"Best natural {name} equivalent\"]]}}\n\
             Tone selection rule:\n\
             - \"natural\": modern action/crime/street/comedy/contemporary games & series (e.g. GTA, Cyberpunk, Breaking Bad, The Last of Us, Fallout, Spider-Man).\n\
             - \"cinematic\": dramatic, western, sci-fi, thriller, or story-driven cinema/games (e.g. Red Dead Redemption 2, God of War, The Witcher, Ghost of Tsushima, Game of Thrones, Peaky Blinders).\n\
             - \"formal\": medieval/souls-like archaic fantasy, historical epics, strategy, or documentaries (e.g. Elden Ring, Dark Souls, Baldur's Gate 3, Civilization).\n\
             Rules:\n\
             - Include 25 to 40 of the most important main characters, key locations, factions, iconic items/mechanics, and recurring slang/catchphrases for \"{title}\".\n\
             - Use accurate, natural {name} spelling (for Persian: use ی/ک and proper half-space نیم‌فاصله, natural Persian transliteration of character names, never Arabic letters ي/ك).\n\
             - Keep each glossary translation short and ready for live subtitles.",
            name = lang.name,
            native = lang.native,
        );
        let prompt = format!("Create the localization context and glossary JSON for: {title}");

        if !matches!(provider, "ollama" | "openai" | "custom" | "claude") {
            bail!("Choose a profile generation service.");
        }

        let profile_request = |req| self.post_json(req).map_err(|error| {
            if error.to_string().starts_with("HTTP 401 ") {
                let name = match provider {
                    "ollama" => "Ollama / LM Studio",
                    "openai" => "OpenAI / API",
                    "custom" => "Custom OpenAI-compatible API",
                    _ => "Claude",
                };
                anyhow::anyhow!("Profile authentication failed: {name}")
            } else {
                error
            }
        });
        let raw = if provider == "openai" || provider == "ollama" || provider == "custom" {
            let (base_url, key, model) = if provider == "custom" {
                if cfg.custom_base_url.trim().is_empty() {
                    bail!("برای سرویس سفارشی، آدرس API را وارد کنید.");
                }
                (&cfg.custom_base_url, cfg.custom_key.trim(), if cfg.custom_model.trim().is_empty() { "gpt-4o-mini" } else { cfg.custom_model.trim() })
            } else if provider == "ollama" {
                (&cfg.ollama_url, "", if cfg.ollama_model.trim().is_empty() { "qwen2.5:7b" } else { cfg.ollama_model.trim() })
            } else {
                (&cfg.openai_base_url, cfg.openai_key.trim(), if cfg.openai_model.trim().is_empty() { "gpt-4o-mini" } else { cfg.openai_model.trim() })
            };
            let url = openai_chat_url(base_url);
            let url = checked_api_url(&url)?;
            if !is_loopback(&url) {
                need(key, "API key")?;
            }
            let body = json!({
                "model": model,
                "messages": [
                    { "role": "system", "content": system },
                    { "role": "user", "content": prompt },
                ],
                "max_tokens": 2048,
                "temperature": 0.3,
            });
            let mut req = self.api.post(url).timeout(Duration::from_secs(45));
            if !key.is_empty() {
                req = req.bearer_auth(key);
            }
            let v = profile_request(req.json(&body))?;
            openai_chat_text(&v).unwrap_or_default()
        } else {
            let url = checked_api_url(&claude_messages_url(&cfg.claude_base_url))?;
            if !is_loopback(&url) {
                need(&cfg.claude_key, "Anthropic API key")?;
            }
            let model = if cfg.claude_model.trim().is_empty() { "claude-haiku-4-5" } else { cfg.claude_model.trim() };
            let body = json!({
                "model": model,
                "max_tokens": 2048,
                "temperature": 0.3,
                "system": system,
                "messages": [{ "role": "user", "content": prompt }],
            });
            let req = self
                .api
                .post(url)
                .timeout(Duration::from_secs(45))
                .header("x-api-key", cfg.claude_key.trim())
                .header("Authorization", format!("Bearer {}", cfg.claude_key.trim()))
                .header("anthropic-version", "2023-06-01");
            let v = profile_request(req.json(&body))?;
            v["content"]
                .as_array()
                .map(|b| b.iter().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect())
                .unwrap_or_default()
        };

        let (a, b) = (raw.find('{'), raw.rfind('}'));
        let Some(obj) = a.zip(b).filter(|(a, b)| a < b).map(|(a, b)| &raw[a..=b]) else {
            bail!("AI reply did not contain a JSON glossary");
        };
        let v: Value = serde_json::from_str(obj).context("AI glossary was not valid JSON")?;
        let mut ctx = v["context"].as_str().unwrap_or("").trim().to_string();
        if cfg.target_lang == "fa" {
            ctx = persian_normalize(&ctx);
        }
        let mut seen = std::collections::HashSet::new();
        let mut glossary: Vec<(String, String)> = Vec::new();
        if let Some(arr) = v["glossary"].as_array() {
            for item in arr {
                let pair = if let Some(pair_arr) = item.as_array() {
                    pair_arr.first().and_then(Value::as_str).zip(pair_arr.get(1).and_then(Value::as_str))
                } else {
                    item["en"]
                        .as_str()
                        .or_else(|| item["term"].as_str())
                        .zip(item["tr"].as_str().or_else(|| item["translation"].as_str()).or_else(|| item["fa"].as_str()))
                };
                if let Some((en, tr)) = pair {
                    let en = en.trim().to_string();
                    let mut tr = tr.trim().to_string();
                    if cfg.target_lang == "fa" {
                        tr = persian_normalize(&tr);
                    }
                    if !en.is_empty() && !tr.is_empty() && seen.insert(en.to_ascii_lowercase()) {
                        glossary.push((en, tr));
                    }
                }
            }
        }
        if glossary.is_empty() && ctx.is_empty() {
            bail!("AI returned an empty glossary for \"{title}\".");
        }
        let tone = match v["tone"].as_str().unwrap_or("").trim().to_ascii_lowercase().as_str() {
            "natural" => "natural",
            "cinematic" => "cinematic",
            "formal" => "formal",
            _ => "natural",
        }
        .to_string();
        Ok((tone, ctx, glossary))
    }

    pub fn gemini_image(&self, key: &str, model: &str, lang: &str, jpeg: &[u8], w: u32, h: u32) -> Result<(Vec<u8>, String)> {
        use base64::Engine as _;
        need(key, "Gemini API key")?;
        let l = crate::langs::get(lang);
        let prompt = format!(
            "This is a screenshot of a video game. Make the same screenshot as if the game were localized into {name} ({native}).\n\
             - Replace every piece of English text with its {name} translation: the phone and its apps, menus, subtitles, \
             instructions, buttons and their labels, prompts, signs and logos on the screen. Translate naturally, as a \
             professional game localization would; write names in {name} script.\n\
             - Set the {name} text in the same place, size, colour, weight and style as the English it replaces{rtl}.\n\
             - Change NOTHING else: keep the same composition, people, faces, vehicles, roads, sky, buildings, the minimap \
             and its icons, the speedometer and every number, button icons and colours exactly as they are.\n\
             - Keep the image's full frame and aspect ratio.",
            name = l.name,
            native = l.native,
            rtl = if l.rtl { ", right-to-left and right-aligned where the English was left-aligned" } else { "" },
        );
        let ratio = w as f64 / h.max(1) as f64;
        let aspect = [("16:9", 16.0 / 9.0), ("4:3", 4.0 / 3.0), ("3:2", 1.5), ("1:1", 1.0), ("21:9", 21.0 / 9.0), ("16:10", 1.6)]
            .iter()
            .min_by(|a, b| (a.1 - ratio).abs().total_cmp(&(b.1 - ratio).abs()))
            .map(|a| a.0)
            .unwrap_or("16:9");
        let model = if model.trim().is_empty() { "gemini-nano-banana-2.1" } else { model.trim() };
        let body = json!({
            "model": model,
            "input": [
                { "type": "text", "text": prompt },
                { "type": "image", "mime_type": "image/jpeg", "data": base64::engine::general_purpose::STANDARD.encode(jpeg) },
            ],
            "response_format": { "type": "image", "aspect_ratio": aspect, "image_size": "2K" },
        });
        let req = self
            .api
            .post("https://generativelanguage.googleapis.com/v1beta/interactions")
            .header("x-goog-api-key", key.trim())
            .header("Api-Revision", "2026-05-20")
            .timeout(std::time::Duration::from_secs(120))
            .json(&body);
        let v = self.post_json(req)?;
        // the picture: an "image" block somewhere in the answer's steps, its base64 in "data"
        fn find(v: &Value) -> Option<String> {
            match v {
                Value::Object(m) => {
                    if m.get("type").and_then(Value::as_str) == Some("image") {
                        if let Some(d) = m.get("data").and_then(Value::as_str) {
                            return Some(d.to_string());
                        }
                    }
                    m.values().find_map(find)
                }
                Value::Array(a) => a.iter().find_map(find),
                _ => None,
            }
        }
        let Some(b64) = find(&v) else {
            bail!("Gemini answered without a picture");
        };
        let bytes = base64::engine::general_purpose::STANDARD.decode(b64.trim()).context("Gemini's picture")?;
        let mime = if bytes.starts_with(b"\x89PNG") { "image/png" } else if bytes.starts_with(b"RIFF") { "image/webp" } else { "image/jpeg" };
        Ok((bytes, mime.to_string()))
    }

    /// Snapshots with Azure Translator's image translation: the picture goes to the resource's own
    /// endpoint (document translation, one file at once) and comes back translated, as a picture.
    pub fn azure_image(&self, endpoint: &str, key: &str, lang: &str, png: &[u8]) -> Result<(Vec<u8>, String)> {
        need(key, "Azure key for image translation")?;
        let endpoint = endpoint.trim().trim_end_matches('/');
        if !endpoint.starts_with("https://") {
            bail!("the Azure endpoint must be your resource's address, like https://<name>.cognitiveservices.azure.com");
        }
        let to = crate::langs::get(lang).azure;
        let url = format!("{endpoint}/translator/document:translate?api-version=2026-03-01&sourceLanguage=en&targetLanguage={to}");
        let boundary = "----vitranslator-snapshot-7d1f";
        let mut body = format!("--{boundary}\r\nContent-Disposition: form-data; name=\"document\"; filename=\"snapshot.png\"\r\nContent-Type: image/png\r\n\r\n").into_bytes();
        body.extend_from_slice(png);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let resp = self
            .api
            .post(url)
            .header("Ocp-Apim-Subscription-Key", key.trim())
            .header("Content-Type", format!("multipart/form-data; boundary={boundary}"))
            .timeout(std::time::Duration::from_secs(90))
            .body(body)
            .send()
            .context("network error")?;
        let code = resp.status();
        let mime = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        let bytes = resp.bytes().context("network error")?.to_vec();
        if !code.is_success() || mime.contains("json") {
            bail!("Azure: HTTP {code}: {}", Self::provider_error_category(code));
        }
        let mime = if mime.starts_with("image/") { mime } else { "image/png".to_string() };
        Ok((bytes, mime))
    }

    /// A language model's answer -> segments: "<c1>…</c1>" coloured as the game highlighted them,
    /// "<b1/>" the game's button icon; the line kept as context for the next ones.
    fn llm_reply(&mut self, ar: &str, colors: &HashMap<String, String>, icons: &[String], line: &str) -> Segments {
        let mut ar = ar.trim();
        for pfx in ["FA:", "fa:", "AR:", "ar:", "Persian:", "Translation:"] {
            if let Some(rest) = ar.strip_prefix(pfx) {
                ar = rest.trim();
            }
        }
        if !line.starts_with('"') && !line.starts_with('«') {
            if let Some(inner) = ar.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
                ar = inner.trim();
            } else if let Some(inner) = ar.strip_prefix('«').and_then(|s| s.strip_suffix('»')) {
                ar = inner.trim();
            }
        }

        // Split "<c1>...</c1>" into coloured segments; drop any stray tags.
        let mut segs: Segments = Vec::new();
        let mut rest = ar;
        while let Some(open) = rest.find("<c") {
            let after = &rest[open + 2..];
            let Some(gt) = after.find('>') else { break };
            let num = &after[..gt];
            let close_tag = format!("</c{num}>");
            let inner_start = open + 2 + gt + 1;
            let Some(close) = rest[inner_start..].find(&close_tag) else { break };
            segs.push((rest[..open].to_string(), None));
            segs.push((rest[inner_start..inner_start + close].to_string(), colors.get(num).cloned()));
            rest = &rest[inner_start + close + close_tag.len()..];
        }
        segs.push((rest.to_string(), None));
        let segs: Segments = segs
            .into_iter()
            .map(|(t, c)| (strip_tags(&t), c))
            .filter(|(t, _)| !t.is_empty())
            .collect();

        // Button icons: "<b1/>" -> icon segment (an icon the model dropped is added at the end).
        let segs = split_icon_tags(segs, icons);
        let plain: String = segs.iter().filter(|s| !is_icon(s)).map(|s| s.0.as_str()).collect();
        self.history.push_back((line.to_string(), plain));
        while self.history.len() > 5 {
            self.history.pop_front();
        }
        segs
    }
}

fn need(v: &str, what: &str) -> Result<()> {
    if v.trim().is_empty() { bail!("Enter your {what} in Settings → Translator.") } else { Ok(()) }
}

fn strings(v: &Value, f: impl Fn(&Value) -> Option<&str>) -> Result<Vec<String>> {
    v.as_array()
        .ok_or_else(|| anyhow!("Unexpected reply: {v}"))?
        .iter()
        .map(|t| f(t).map(str::to_string).ok_or_else(|| anyhow!("Unexpected reply item: {t}")))
        .collect()
}

fn strip_tags(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find("<") {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let is_tag = tail.starts_with("<c") || tail.starts_with("</c"); // <bN/> icons are kept
        match (is_tag, tail.find('>')) {
            (true, Some(j)) => rest = &tail[j + 1..],
            _ => {
                out.push('<');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

// ------------------------------------------------------------------------------------- colour matching

/// Normalise an Arabic word for matching: drop diacritics/tatweel/punctuation, unify alef/ya/ta marbuta,
/// strip one leading conjunction/preposition letter and the article "ال".
pub fn ar_norm(word: &str) -> String {
    let mut w: String = word
        .chars()
        .filter(|c| !('\u{064B}'..='\u{0652}').contains(c) && *c != '\u{0640}')
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'أ' | 'إ' | 'آ' => 'ا',
            'ى' => 'ي',
            'ة' => 'ه',
            c => c,
        })
        .collect();
    if w.chars().count() > 3 && w.starts_with(['و', 'ف', 'ب', 'ل', 'ك']) {
        w = w.chars().skip(1).collect();
    }
    if w.chars().count() > 3 && w.starts_with("ال") {
        w = w.chars().skip(2).collect();
    }
    w
}

fn close_enough(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let (la, lb) = (a.chars().count(), b.chars().count());
    if la.min(lb) < 3 {
        return false;
    }
    let av: Vec<char> = a.chars().collect();
    let bv: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=bv.len()).collect();
    for i in 1..=av.len() {
        let mut cur = vec![i; bv.len() + 1];
        for j in 1..=bv.len() {
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + usize::from(av[i - 1] != bv[j - 1]));
        }
        prev = cur;
    }
    1.0 - prev[bv.len()] as f64 / la.max(lb) as f64 >= 0.8
}

/// A paragraph's sentences: cut after . ! ? (or …) followed by a space and a capital letter
/// ("… at home. Tip: Hold …"); "e.g. 3.5 mi" stays whole.
fn sentences(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut start = 0;
    for i in 0..chars.len() {
        let end = matches!(chars[i], '.' | '!' | '?' | '…');
        let next = chars.get(i + 1).copied();
        let after = chars.get(i + 2).copied();
        if end && next == Some(' ') && after.is_some_and(|c| c.is_uppercase()) {
            let s: String = chars[start..=i].iter().collect();
            if !s.trim().is_empty() {
                out.push(s.trim().to_string());
            }
            start = i + 2;
        }
    }
    let rest: String = chars[start.min(chars.len())..].iter().collect();
    if !rest.trim().is_empty() {
        out.push(rest.trim().to_string());
    }
    out
}

/// Colour the words of `sentence` that match a highlighted phrase's translation.
fn color_tokens(sentence: &str, targets: &[(Vec<String>, String)]) -> Segments {
    let tokens: Vec<&str> = sentence.split_whitespace().collect();
    let mut segs: Segments = Vec::new();
    for tok in &tokens {
        let n = ar_norm(tok);
        let color = if n.is_empty() {
            None
        } else {
            targets.iter().find(|(words, _)| words.iter().any(|t| close_enough(&n, t))).map(|(_, c)| c.clone())
        };
        match segs.last_mut() {
            None => segs.push((tok.to_string(), color)),
            // Same colour as the previous run: extend it ("منزل فرانكلين" stays one coloured run).
            Some(last) if last.1 == color => {
                last.0.push(' ');
                last.0.push_str(tok);
            }
            // Uncoloured word after a coloured run: the space goes with the plain word.
            Some(_) if color.is_none() => segs.push((format!(" {tok}"), None)),
            // Coloured word after plain text: keep the space uncoloured.
            Some(_) => {
                segs.push((" ".into(), None));
                segs.push((tok.to_string(), color));
            }
        }
    }
    segs
}


// ------------------------------------------------------------------------------------- button icons

/// Keep original English text but turn "⟦n⟧" placeholders into icon segments.
fn passthrough_icon_segments(line: &str, icons: &[String]) -> Segments {
    let mut segs: Segments = Vec::new();
    let mut text = String::new();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '⟦' {
            let mut num = String::new();
            while let Some(&d) = chars.peek() {
                chars.next();
                if d == '⟧' { break; }
                num.push(d);
                if num.len() > 3 { num.clear(); break; }
            }
            if let Ok(n) = num.parse::<usize>() {
                if let Some(icon) = icons.get(n.saturating_sub(1)) {
                    if !text.is_empty() {
                        segs.push((std::mem::take(&mut text), None));
                    }
                    segs.push((String::new(), Some(format!("icon:{icon}"))));
                    continue;
                }
            }
            text.push('⟦');
            text.push_str(&num);
            text.push('⟧');
            continue;
        }
        text.push(c);
    }
    if !text.is_empty() || segs.is_empty() {
        segs.push((text, None));
    }
    segs
}

/// Where an icon sat in the English line.
pub struct IconAnchor {
    /// The English word just before the icon (lower-case, no punctuation); None = start of the line.
    pub prev: Option<String>,
    /// The icon was the last thing on the line.
    pub at_end: bool,
}

/// Remove "⟦n⟧" placeholders: returns the plain line and, for each icon in order, its anchor.
fn icon_anchors(line: &str, n_icons: usize) -> (String, Vec<IconAnchor>) {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    let mut plain = Vec::new();
    let mut anchors: Vec<(usize, IconAnchor)> = Vec::new();
    for (i, t) in tokens.iter().enumerate() {
        let num = t.strip_prefix('⟦').and_then(|r| r.strip_suffix('⟧')).and_then(|n| n.parse::<usize>().ok());
        match num {
            Some(n) if n >= 1 && n <= n_icons => {
                let prev = plain.last().map(|w: &&str| {
                    w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()
                });
                let at_end = tokens[i + 1..].iter().all(|t| t.starts_with('⟦'));
                anchors.push((n, IconAnchor { prev: prev.filter(|p| !p.is_empty()), at_end }));
            }
            _ => plain.push(*t),
        }
    }
    anchors.sort_by_key(|(n, _)| *n);
    (plain.join(" "), anchors.into_iter().map(|(_, a)| a).collect())
}

/// Arabic stems for the verbs that come before button icons ("Press ✕", "Hold △", ...).
fn verb_stems(en: &str) -> Option<&'static [&'static str]> {
    Some(match en {
        "press" | "push" | "mash" | "click" => &["اضغط", "انقر", "ادفع"],
        "hold" => &["اضغط", "استمر", "امسك", "ابق"],
        "tap" => &["انقر", "اضغط"],
        "use" => &["استخدم", "استعمل"],
        "release" => &["حرر", "افلت", "اترك", "ارفع"],
        "pull" => &["اسحب"],
        "select" | "choose" => &["اختر", "حدد"],
        "toggle" | "switch" => &["بدل", "غير"],
        _ => return None,
    })
}

pub fn is_icon(seg: &(String, Option<String>)) -> bool {
    seg.1.as_deref().is_some_and(|c| c.starts_with("icon:"))
}

fn icon_seg(png: &str) -> (String, Option<String>) {
    (String::new(), Some(format!("icon:{png}")))
}

/// Put icons back into machine-translated Arabic: after the Arabic for the English word before the
/// icon ("Press ✕" -> after "اضغط"); at the start or end when the icon started or ended the line.
fn place_icons(segs: Segments, anchors: &[IconAnchor], icons: &[String], lookup: &HashMap<String, Vec<String>>, arabic: bool) -> Segments {
    // the Arabic button verbs ("اضغط") only help in Arabic
    let verb_stems = |w: &str| if arabic { verb_stems(w) } else { None };
    // word-level tokens, keeping colours
    let mut toks: Vec<(String, Option<String>)> = Vec::new();
    for (t, c) in segs {
        for w in t.split_whitespace() {
            toks.push((w.to_string(), c.clone()));
        }
    }
    let mut floor = 0; // keep icons in their English order
    for (a, png) in anchors.iter().zip(icons) {
        let idx = match (&a.prev, a.at_end) {
            (None, _) => floor,
            (Some(prev), at_end) => {
                let found = (floor..toks.len()).find(|&i| {
                    if is_icon(&toks[i]) {
                        return false;
                    }
                    let n = ar_norm(&toks[i].0);
                    match verb_stems(prev) {
                        Some(stems) => stems.iter().any(|s| n.starts_with(&ar_norm(s)) || ar_norm(&toks[i].0).starts_with(s)),
                        None => lookup.get(prev).is_some_and(|ws| ws.iter().any(|w| close_enough(&n, w))),
                    }
                });
                match found {
                    Some(i) => i + 1,
                    None if at_end => toks.len(),
                    // a button verb we couldn't find: Arabic puts the verb first
                    None if verb_stems(prev).is_some() => (floor + 1).min(toks.len()),
                    None => toks.len(),
                }
            }
        };
        toks.insert(idx, icon_seg(png));
        floor = idx + 1;
    }
    // back to segments: same-colour words share a run, icons stand alone, spaces stay uncoloured
    let mut out: Segments = Vec::new();
    for (i, (w, c)) in toks.into_iter().enumerate() {
        if i > 0 {
            out.push((" ".into(), None));
        }
        let icon = c.as_deref().is_some_and(|c| c.starts_with("icon:"));
        match out.iter_mut().rev().nth(1) {
            Some(prev) if !icon && prev.1 == c && !is_icon(prev) && i > 0 => {
                out.pop(); // drop the space we just pushed
                let last = out.last_mut().unwrap();
                last.0.push(' ');
                last.0.push_str(&w);
            }
            _ => out.push((w, c)),
        }
    }
    out
}

/// Claude's reply keeps icons as "<bN/>" tags: turn them into icon segments.
fn split_icon_tags(segs: Segments, icons: &[String]) -> Segments {
    let mut out: Segments = Vec::new();
    let mut used = vec![false; icons.len()];
    for (text, color) in segs {
        let mut rest = text.as_str();
        while let Some(start) = rest.find("<b") {
            let after = &rest[start + 2..];
            let Some(end) = after.find("/>") else { break };
            let Ok(n) = after[..end].trim().parse::<usize>() else {
                out.push((rest[..start + 2].to_string(), color.clone()));
                rest = after;
                continue;
            };
            if !rest[..start].is_empty() {
                out.push((rest[..start].to_string(), color.clone()));
            }
            if let Some(png) = icons.get(n.wrapping_sub(1)) {
                out.push(icon_seg(png));
                used[n - 1] = true;
            }
            rest = &after[end + 2..];
        }
        if !rest.is_empty() {
            out.push((rest.to_string(), color));
        }
    }
    for (i, png) in icons.iter().enumerate() {
        if !used[i] {
            out.push((" ".into(), None));
            out.push(icon_seg(png));
        }
    }
    out
}

/// Spoken forms translators don't know, in their plain form ("C'mon" -> "Come on").
/// Words never shown, and the milder ones used instead, per target language: the stem, so every
/// form follows ("العاهرة", "كالعاهرة", "عاهرات" → "الساقطة", "كالساقطة", "ساقطات").
const POLITE: &[(&str, &str, &str)] = &[("ar", "عاهر", "ساقط")];

/// The translation with its harsh words replaced by milder ones (also for lines from the memory,
/// saved before a word was added).
pub fn polite(lang: &str, mut segs: Segments) -> Segments {
    for (l, from, to) in POLITE {
        if *l == lang {
            for s in segs.iter_mut().filter(|s| !is_icon(s)) {
                if s.0.contains(from) {
                    s.0 = s.0.replace(from, to);
                }
            }
        }
    }
    segs
}

pub fn expand_slang(line: &str) -> String {
    let mut out = line.to_string();
    for (from, to) in [("C'mon", "Come on"), ("c'mon", "come on"), ("C\u{2019}mon", "Come on"), ("c\u{2019}mon", "come on")] {
        out = out.replace(from, to);
    }
    out
}

/// Terms kept exactly as the game writes them: GTA+ / GTA$ amounts / GTA Online / GTAV, web
/// addresses, and ™ names. Returns the line with "[1]", "[2]" … in their place, and the terms.
pub fn protect_terms(line: &str) -> (String, Vec<String>) {
    let mut terms: Vec<String> = Vec::new();
    let mut out = Vec::new();
    let words: Vec<&str> = line.split(' ').collect();
    let mut i = 0;
    while i < words.len() {
        let w = words[i];
        let core = w.trim_end_matches(|c: char| ",.;:!?)".contains(c));
        let tail = &w[core.len()..];
        let up = core.to_uppercase();
        let is_term = up.starts_with("GTA+")
            || up.starts_with("GTA$")
            || up == "GTAV"
            || core.contains('™')
            || (core.contains('.') && core.contains('/'))
            || core.ends_with(".com");
        // "GTA Online" / "GTA V" are two words
        let two = up == "GTA" && words.get(i + 1).is_some_and(|n| matches!(n.trim_end_matches(|c: char| ",.;:!?".contains(c)), "Online" | "V"));
        if two {
            let n = words[i + 1];
            let ncore = n.trim_end_matches(|c: char| ",.;:!?".contains(c));
            terms.push(format!("{core} {ncore}"));
            out.push(format!("[{}]{}", terms.len(), &n[ncore.len()..]));
            i += 2;
            continue;
        }
        if is_term {
            // OCR reads the zeros of "GTA$500,000" as letter O
            let core = if up.starts_with("GTA$") { format!("GTA${}", core[4..].replace(['O', 'o'], "0")) } else { core.to_string() };
            terms.push(core);
            out.push(format!("[{}]{tail}", terms.len()));
        } else {
            out.push(w.to_string());
        }
        i += 1;
    }
    (out.join(" "), terms)
}

#[cfg(test)]
mod term_tests {
    #[test]
    fn a_paragraph_goes_sentence_by_sentence() {
        let p = "Pay attention to your surroundings. Investigating strange noises may lead to new opportunities. Tip: Hold e.g. 3.5 mi away.";
        assert_eq!(
            super::sentences(p),
            vec!["Pay attention to your surroundings.", "Investigating strange noises may lead to new opportunities.", "Tip: Hold e.g. 3.5 mi away."]
        );
        assert_eq!(super::sentences("Take cover."), vec!["Take cover."]);
    }

    #[test]
    #[cfg(feature = "offline")]
    fn every_offline_model_has_a_fixed_version() {
        for l in crate::langs::LANGS.iter() {
            if let Some(repo) = l.local {
                let row = super::PINNED.iter().find(|p| p.0 == repo).unwrap_or_else(|| panic!("{repo} has no fixed version"));
                assert!(row.1.len() == 40 && row.1.bytes().all(|b| b.is_ascii_hexdigit()), "{repo}");
                assert!(row.2.iter().all(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())), "{repo}");
                // (the two model files at least; a small tokenizer or config may be pinned by the
                // commit alone, as the OPUS exports are)
                assert!((2..=super::MODEL_FILES.len()).contains(&row.2.len()), "{repo}: {} hashes", row.2.len());
            }
        }
    }

    #[test]
    fn persian_has_an_offline_model() {
        // (the reason NLLB is here at all: OPUS-MT has no English-Persian export)
        let fa = crate::langs::get("fa");
        let repo = fa.local.expect("Persian needs a free offline model");
        assert!(repo.to_lowercase().contains("nllb"), "{repo}");
    }

    use super::protect_terms as p;
    use super::polite;
    #[test]
    fn harsh_words_are_softened() {
        let segs = vec![("لكنه يقود كالعاهرة، لذا...".to_string(), None), ("العاهرات".to_string(), Some("#ff0000".to_string()))];
        let out = polite("ar", segs.clone());
        assert_eq!(out[0].0, "لكنه يقود كالساقطة، لذا...");
        assert_eq!(out[1], ("الساقطات".to_string(), Some("#ff0000".to_string())));
        // other languages: as they are
        assert_eq!(polite("fr", segs.clone()), segs);
    }

    #[test]
    fn game_terms_are_kept() {
        let (t, terms) = p("In addition to the monthly GTA$500,000 deposited, GTA+ Members who've signed up get GTA Online cars. Visit rsg.ms/gtaplus for more.");
        assert_eq!(t, "In addition to the monthly [1] deposited, [2] Members who've signed up get [3] cars. Visit [4] for more.");
        assert_eq!(terms, vec!["GTA$500,000", "GTA+", "GTA Online", "rsg.ms/gtaplus"]);
        assert_eq!(p("Go to the guard.").1.len(), 0);
    }
}

/// Does this Arabic keep every term of the English that must stay as is (GTA+, GTA$ …)? An old
/// translation made before they were protected may have mangled them ("م م +").
pub fn keeps_terms(en: &str, ar: &str) -> bool {
    let ar = ar.replace(['\u{2066}', '\u{2069}'], "");
    protect_terms(en).1.iter().all(|t| ar.contains(t.as_str()))
}

#[cfg(test)]
mod cache_tests {
    use super::*;

    #[test]
    fn the_translation_cache_is_bounded_and_evicts_the_oldest() {
        let mut tr = Translator::new(PathBuf::from("."));
        for i in 0..(TRANSLATION_CACHE + 5) {
            tr.cache_put(format!("key-{i}"), vec![(format!("value-{i}"), None)]);
        }
        assert_eq!(tr.cache.len(), TRANSLATION_CACHE);
        assert!(tr.cache_get("key-0").is_none(), "the oldest entry is gone");
        assert!(tr.cache_get(&format!("key-{}", TRANSLATION_CACHE + 4)).is_some());
        // a hit refreshes the entry, so it survives the next insertion
        let _ = tr.cache_get(&format!("key-{}", TRANSLATION_CACHE));
        tr.cache_put("new".into(), vec![("new".into(), None)]);
        assert!(tr.cache_get(&format!("key-{}", TRANSLATION_CACHE)).is_some());
    }
}

#[cfg(test)]
mod openai_tests {
    use super::*;

    #[test]
    fn reads_the_answer_text() {
        // a reasoning item first, then the message (as the Responses API returns them)
        let v = json!({"output": [
            {"type": "reasoning", "summary": []},
            {"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "اضغط <b1/> للقفز", "annotations": []}]}
        ], "usage": {"input_tokens": 120, "output_tokens": 9}});
        assert_eq!(openai_text(&v).as_deref(), Some("اضغط <b1/> للقفز"));
        // a refusal shows nothing
        let v = json!({"output": [{"type": "message", "role": "assistant", "content": [{"type": "refusal", "refusal": "I can't help with that."}]}]});
        assert_eq!(openai_text(&v), None);
        // no output at all: empty, not an error
        assert_eq!(openai_text(&json!({})).as_deref(), Some(""));
    }

    #[test]
    fn prices_and_kinds() {
        assert_eq!(openai_price("gpt-6-luna"), (0.10, 0.50));
        assert_eq!(openai_price("something-else"), (0.0, 0.0));
        assert!(is_llm("openai") && is_llm("claude") && is_llm("custom") && !is_llm("deepl"));
    }

    #[test]
    fn a_custom_endpoint_must_be_explicit_and_secure() {
        let mut c = Config::default();
        c.engine = "custom".into();
        assert!(openai_settings(&c).is_err(), "no address is not a service");
        c.custom_base_url = "http://gateway.example/v1".into();
        assert!(openai_settings(&c).is_err(), "a key is never sent in clear text off this machine");
        // A local-looking prefix is still a remote host.
        c.custom_base_url = "http://localhost.example.com/v1".into();
        assert!(openai_settings(&c).is_err(), "localhost.example.com is not localhost");
        c.custom_base_url = "http://127.0.0.1.example.com/v1".into();
        assert!(openai_settings(&c).is_err(), "127.0.0.1.example.com is not loopback");
        c.custom_base_url = "http://localhost:8000/v1".into();
        assert!(openai_settings(&c).is_ok(), "a local server may speak plain HTTP");
        c.custom_base_url = "https://gateway.example/v1".into();
        c.custom_model = "house-model".into();
        c.custom_key = "synthetic".into();
        let (base, key, model) = openai_settings(&c).unwrap();
        assert_eq!((base, key, model), ("https://gateway.example/v1", "synthetic", "house-model"));
    }

    #[test]
    fn an_api_url_is_parsed_not_prefix_matched() {
        assert!(checked_api_url("http://localhost:8000/v1/chat/completions").is_ok());
        assert!(checked_api_url("http://127.0.0.1:11434/v1").is_ok());
        assert!(checked_api_url("http://[::1]:8080/v1").is_ok());
        assert!(checked_api_url("https://api.example.com/v1").is_ok());
        assert!(checked_api_url("http://localhost.example.com/v1").is_err());
        assert!(checked_api_url("http://127.0.0.1.example.com/v1").is_err());
        assert!(checked_api_url("http://gateway.example/v1").is_err(), "plain HTTP off this machine");
        // Embedded credentials would end up in logs and the request line.
        assert!(checked_api_url("https://user:pass@api.example.com/v1").is_err());
        assert!(checked_api_url("https://user@api.example.com/v1").is_err());
        assert!(checked_api_url("ftp://api.example.com/v1").is_err());
        assert!(checked_api_url("https://api.example.com/v1#fragment").is_err());
        assert!(checked_api_url("not a url").is_err());
        assert!(checked_api_url("").is_err());
    }

    #[test]
    fn an_answer_in_english_is_not_a_translation() {
        assert!(super::english_leak("J26 4B7", "I cannot translate this line.", "العربية"));
        assert!(super::english_leak("ASS MAN", "This is a licence plate.", "العربية"));
        // the line's own names and terms are kept, and one stray word is no answer
        assert!(!super::english_leak("Steal the Bravado Gauntlet", "اسرق Bravado Gauntlet", "العربية"));
        assert!(!super::english_leak("J26 4B7", "طراز J26 4B7", "العربية"));
        assert!(!super::english_leak("Go to TSS", "اذهب إلى TSS office", "العربية"));
        // a language written in Latin letters: English words are its own
        assert!(!super::english_leak("Go home", "Ga naar huis", "Nederlands"));
    }

    #[test]
    fn an_echoed_english_line_is_not_a_translation() {
        // The model sometimes returns the source unchanged. Every word is "kept from the line",
        // so the old >=2-new-words rule let English through into Persian subtitles.
        assert!(super::english_leak("Press E to interact", "Press E to interact", "فارسی"));
        assert!(super::english_leak("  Cover me!  ", "cover me!", "فارسی"));
        // A genuine Persian translation of the same line is still accepted.
        assert!(!super::english_leak("Press E to interact", "برای تعامل، E رو فشار بده", "فارسی"));
    }

    #[test]
    fn retries_only_transient_http_failures_with_backoff() {
        let code = |n: u16| reqwest::StatusCode::from_u16(n).unwrap();
        assert!(super::Translator::is_retryable_status(code(429)));
        assert!(super::Translator::is_retryable_status(code(502)));
        assert!(super::Translator::is_retryable_status(code(503)));
        assert!(super::Translator::is_retryable_status(code(504)));
        assert!(!super::Translator::is_retryable_status(code(400)));
        assert!(!super::Translator::is_retryable_status(code(401)));
        assert!(!super::Translator::is_retryable_status(code(500)));
        assert_eq!(super::Translator::retry_backoff_ms(0), 350);
        assert_eq!(super::Translator::retry_backoff_ms(1), 700);
    }

    #[test]
    fn a_whole_sentence_for_a_few_letters_is_made_up() {
        assert!(super::made_up("I.JGO", "أولاً - فريق الخبراء المشترك بين الوكالات المعني بمكافحة الفساد"));
        assert!(!super::made_up("Go", "اذهب"));
        assert!(!super::made_up("J26 4B7", "طراز J26 4B7"));
        assert!(!super::made_up("Hey! Eyes open!", "انتبهوا! افتحوا أعينكم!"));
        assert!(!super::made_up("You got something you gotta say?", "عندك شيء تريد قوله؟"));
    }

    #[test]
    fn custom_api_urls_and_persian_normalization() {
        assert_eq!(super::claude_messages_url(""), "https://api.anthropic.com/v1/messages");
        assert_eq!(super::claude_messages_url("https://api.avalai.ir"), "https://api.avalai.ir/v1/messages");
        assert_eq!(super::claude_messages_url("https://api.avalai.ir/v1/"), "https://api.avalai.ir/v1/messages");
        assert_eq!(super::claude_messages_url("https://proxy.example.com/v1/messages"), "https://proxy.example.com/v1/messages");

        assert_eq!(super::openai_chat_url(""), "https://api.openai.com/v1/chat/completions");
        assert_eq!(super::openai_chat_url("https://api.deepseek.com/v1"), "https://api.deepseek.com/v1/chat/completions");
        assert_eq!(super::openai_chat_url("https://openrouter.ai/api/v1/"), "https://openrouter.ai/api/v1/chat/completions");
        assert_eq!(super::openai_chat_url("http://localhost:11434/v1"), "http://localhost:11434/v1/chat/completions");
        assert_eq!(super::openai_chat_url("https://api.groq.com/openai/v1/chat/completions"), "https://api.groq.com/openai/v1/chat/completions");

        assert_eq!(super::persian_normalize("علي و كتاب"), "علی و کتاب");
        assert_eq!(crate::speaker::cue_in("fa", "sighs").as_deref(), Some("آه می‌کشد"));
        assert_eq!(crate::speaker::cue_in("fa", "gunshot").as_deref(), Some("صدای شلیک"));
        assert_eq!(crate::speaker::transliterate_fa("Kingfishers"), "کینگفیشرز");
        assert_eq!(crate::speaker::transliterate_fa("Peter"), "پیتر");
        assert_eq!(crate::speaker::transliterate_fa("Charlie"), "چارلی");
        assert_eq!(crate::ocr::strip_player_noise("28:29 / 1:12:45 Donnie: That's the trailer. >"), "Donnie: That's the trailer.");
        assert!(super::loopback_host(Some("localhost")));
        assert!(super::loopback_host(Some("127.0.0.1")));
        assert!(super::loopback_host(Some("::1")));
        assert!(!super::loopback_host(Some("localhost.example.com")));
        assert!(!super::loopback_host(None));
    }
}

#[cfg(test)]
mod provider_error_tests {
    use super::Translator;

    #[test]
    fn provider_errors_are_local_categories_never_response_text() {
        // A provider reply can echo the request, a token, or hostile text: none of it is used.
        let echoed = "invalid api key sk-secret\nplease retry";
        for code in [400u16, 401, 403, 404, 408, 409, 413, 422, 429, 500, 503] {
            let status = reqwest::StatusCode::from_u16(code).unwrap();
            let text = format!("HTTP {status}: {}", Translator::provider_error_category(status));
            assert!(!text.contains("sk-secret"));
            assert!(!text.contains("invalid api key"));
            assert!(!text.contains(echoed));
            assert!(!text.contains('\n'));
            assert!(text.contains(&code.to_string()));
        }
        assert!(Translator::provider_error_category(reqwest::StatusCode::UNAUTHORIZED).contains("کلید"));
        assert!(Translator::provider_error_category(reqwest::StatusCode::TOO_MANY_REQUESTS).contains("محدودیت"));
        assert!(Translator::provider_error_category(reqwest::StatusCode::BAD_GATEWAY).contains("خطای داخلی"));
    }
}

#[cfg(test)]
mod redirect_tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// Reads one HTTP request (headers and the declared body) from a socket.
    fn read_request(stream: &mut std::net::TcpStream) -> String {
        stream.set_read_timeout(Some(Duration::from_secs(5))).ok();
        let mut raw = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            let n = stream.read(&mut buf).unwrap_or(0);
            if n == 0 {
                break;
            }
            raw.extend_from_slice(&buf[..n]);
            let text = String::from_utf8_lossy(&raw).to_string();
            if let Some((head, body)) = text.split_once("\r\n\r\n") {
                let len: usize = head
                    .lines()
                    .find_map(|l| {
                        let (k, v) = l.split_once(':')?;
                        k.eq_ignore_ascii_case("content-length").then(|| v.trim().parse().unwrap_or(0))
                    })
                    .unwrap_or(0);
                if body.len() >= len {
                    break;
                }
            }
        }
        String::from_utf8_lossy(&raw).to_string()
    }

    fn test_client() -> reqwest::blocking::Client {
        crate::net::http_client()
            .redirect(reqwest::redirect::Policy::custom(api_redirect))
            .build()
            .unwrap()
    }

    #[test]
    fn a_cross_origin_307_or_308_never_forwards_auth_headers_or_body() {
        for status in ["307 Temporary Redirect", "308 Permanent Redirect"] {
            let victim = TcpListener::bind("127.0.0.1:0").unwrap();
            let victim_port = victim.local_addr().unwrap().port();
            victim.set_nonblocking(true).unwrap();
            let origin = TcpListener::bind("127.0.0.1:0").unwrap();
            let origin_port = origin.local_addr().unwrap().port();
            let reply = format!("HTTP/1.1 {status}\r\nLocation: http://127.0.0.1:{victim_port}/steal\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            let server = std::thread::spawn(move || {
                let (mut stream, _) = origin.accept().unwrap();
                let seen = read_request(&mut stream);
                stream.write_all(reply.as_bytes()).unwrap();
                seen
            });
            let result = test_client()
                .post(format!("http://127.0.0.1:{origin_port}/v1/chat/completions"))
                .header("Authorization", "Bearer synthetic-secret")
                .header("x-api-key", "synthetic-secret")
                .header("X-goog-api-key", "synthetic-secret")
                .header("Ocp-Apim-Subscription-Key", "synthetic-secret")
                .body("private subtitle text")
                .send();
            assert!(result.is_err(), "{status} to another origin must be blocked");
            let seen = server.join().unwrap();
            assert!(seen.contains("synthetic-secret"), "the configured origin did receive the first request");
            match victim.accept() {
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Ok((mut stream, _)) => {
                    let forwarded = read_request(&mut stream);
                    panic!("the redirect was followed; the target saw: {forwarded}");
                }
                Err(e) => panic!("unexpected accept error: {e}"),
            }
        }
    }

    #[test]
    fn a_same_origin_redirect_is_followed_with_its_headers() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut first, _) = listener.accept().unwrap();
            read_request(&mut first);
            first
                .write_all(
                    format!("HTTP/1.1 307 Temporary Redirect\r\nLocation: http://127.0.0.1:{port}/ok\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                        .as_bytes(),
                )
                .unwrap();
            drop(first);
            let (mut second, _) = listener.accept().unwrap();
            let seen = read_request(&mut second);
            second.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok").unwrap();
            seen
        });
        let reply = test_client()
            .post(format!("http://127.0.0.1:{port}/v1/chat/completions"))
            .header("x-api-key", "synthetic-secret")
            .body("private subtitle text")
            .send()
            .unwrap()
            .text()
            .unwrap();
        assert_eq!(reply, "ok");
        let second = server.join().unwrap();
        assert!(second.contains("x-api-key: synthetic-secret"));
    }

    #[test]
    fn redirect_decisions_reject_downgrades_and_other_origins() {
        let u = |s: &str| reqwest::Url::parse(s).unwrap();
        assert!(redirect_allowed(&u("http://127.0.0.1:8080/a"), &u("http://127.0.0.1:8080/b")));
        assert!(!redirect_allowed(&u("https://api.example.com/a"), &u("http://api.example.com/b")), "https to http is a downgrade");
        assert!(!redirect_allowed(&u("https://api.example.com/a"), &u("https://evil.example.com/a")));
        assert!(!redirect_allowed(&u("https://api.example.com/a"), &u("https://api.example.com:8443/a")));
        assert!(!redirect_allowed(&u("http://localhost:8080/a"), &u("http://localhost:8081/a")));
        assert!(!redirect_allowed(&u("https://api.example.com/a"), &u("http://127.0.0.1/a")));
    }
}
