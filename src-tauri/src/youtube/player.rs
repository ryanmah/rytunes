//! Direct audio-address lookup through YouTube's player API, using the
//! visionOS client (the one yt-dlp itself tries first): it needs no
//! JavaScript solving and no proof-of-origin token, so the lookup is a single
//! request instead of starting yt-dlp. Anything unusual falls back to yt-dlp.

use std::collections::HashMap;
use std::time::Duration;

use serde_json::{json, Value};

const CLIENT_NAME: &str = "VISIONOS";
const CLIENT_ID: &str = "101";
const CLIENT_VERSION: &str = "1.02";
const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";

fn body(video_id: &str) -> Value {
    json!({
        "context": { "client": {
            "clientName": CLIENT_NAME, "clientVersion": CLIENT_VERSION,
            "deviceMake": "Apple", "deviceModel": "RealityDevice17,1",
            "userAgent": USER_AGENT, "osName": "visionOS", "osVersion": "26.5.23O471",
            "hl": "en", "gl": "US",
        }},
        "videoId": video_id,
        "contentCheckOk": true,
        "racyCheckOk": true,
    })
}

/// Picks the best AAC audio (itag 140 first) from a player response.
pub fn pick_audio(resp: &Value) -> Result<String, String> {
    let status = resp.pointer("/playabilityStatus/status").and_then(Value::as_str).unwrap_or("");
    if status != "OK" {
        let reason = resp.pointer("/playabilityStatus/reason").and_then(Value::as_str).unwrap_or(status);
        return Err(format!("not playable: {reason}"));
    }
    let formats = resp.pointer("/streamingData/adaptiveFormats").and_then(Value::as_array).ok_or("no formats")?;
    let mut best: Option<(i64, &str)> = None;
    for f in formats {
        let mime = f["mimeType"].as_str().unwrap_or("");
        let Some(url) = f["url"].as_str() else { continue }; // ciphered: leave it to yt-dlp
        if !mime.starts_with("audio/mp4") {
            continue;
        }
        let score = if f["itag"].as_i64() == Some(140) { i64::MAX } else { f["bitrate"].as_i64().unwrap_or(0) };
        if best.map_or(true, |(s, _)| score > s) {
            best = Some((score, url));
        }
    }
    best.map(|(_, u)| u.to_string()).ok_or_else(|| "no direct AAC audio".into())
}

/// Returns the audio address and the headers to fetch it with.
pub fn audio_url(video_id: &str) -> Result<(String, HashMap<String, String>), String> {
    let http = reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(4))
        .timeout(Duration::from_secs(6))
        .build()
        .map_err(|e| e.to_string())?;
    let resp: Value = http
        .post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false")
        .header("X-YouTube-Client-Name", CLIENT_ID)
        .header("X-YouTube-Client-Version", CLIENT_VERSION)
        .header("Origin", "https://www.youtube.com")
        .json(&body(video_id))
        .send()
        .and_then(|r| r.error_for_status())
        .and_then(|r| r.json())
        .map_err(|e| e.to_string())?;
    let url = pick_audio(&resp)?;
    Ok((url, HashMap::from([("User-Agent".to_string(), USER_AGENT.to_string())])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_aac_and_skips_ciphered() {
        let r = json!({
            "playabilityStatus": {"status": "OK"},
            "streamingData": {"adaptiveFormats": [
                {"itag": 251, "mimeType": "audio/webm; codecs=\"opus\"", "bitrate": 160000, "url": "https://x/opus"},
                {"itag": 139, "mimeType": "audio/mp4; codecs=\"mp4a.40.5\"", "bitrate": 48000, "url": "https://x/139"},
                {"itag": 140, "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"", "bitrate": 130000, "url": "https://x/140"},
                {"itag": 141, "mimeType": "audio/mp4", "bitrate": 260000, "signatureCipher": "s=..."},
            ]}
        });
        assert_eq!(pick_audio(&r).unwrap(), "https://x/140");
        let blocked = json!({"playabilityStatus": {"status": "LOGIN_REQUIRED", "reason": "Sign in to confirm your age"}});
        assert!(pick_audio(&blocked).unwrap_err().contains("age"));
    }
}
