// Brain adapter. Your existing assistant stays the brain; this only normalises what it sends back.
const EMOTIONS = ['neutral', 'happy', 'love', 'sad', 'cry', 'angry', 'surprised', 'curious', 'sleepy'];
const GESTURES = ['wave', 'nod', 'shake', 'jump', 'dance'];

function normalise(reply) {
  const raw = typeof reply === 'string' ? { response: reply } : reply || {};
  let text = String(raw.response ?? raw.reply ?? raw.text ?? '');
  let { emotion, gesture } = raw;
  // inline tags such as "[happy] [wave] Hi!"
  text = text.replace(/\[(\w+)\]\s*/g, (all, tag) => {
    const t = tag.toLowerCase();
    if (EMOTIONS.includes(t)) { emotion = emotion || t; return ''; }
    if (GESTURES.includes(t)) { gesture = gesture || t; return ''; }
    return all;
  }).trim();
  return {
    response: text || '…',
    emotion: EMOTIONS.includes(emotion) ? emotion : 'neutral',
    gesture: GESTURES.includes(gesture) ? gesture : null,
    typing: raw.typing !== false,
  };
}

// Used only when no backend is configured or it cannot be reached. Simple rules, no AI.
function offline(message, name) {
  const m = String(message || '').toLowerCase();
  const rules = [
    [/\b(hi|hello|hey)\b/, `Hi! ${name} is here. [happy] [wave]`],
    [/\b(sad|tired|stressed|bad day)\b/, 'Oh no… take a small break with me? [sad]'],
    [/\b(love|cute|good girl|thank)/, 'Ehehe, that makes me so happy! [love]'],
    [/\b(stupid|hate|bad|go away)\b/, 'Hmph! That was mean. [angry] [shake]'],
    [/\b(dance|party)\b/, 'Watch this! [happy] [dance]'],
    [/\?\s*$/, "I can't think that through offline. Connect my backend and ask me again. [curious]"],
  ];
  const hit = rules.find(([re]) => re.test(m));
  return normalise(hit ? hit[1] : "I'm listening! My backend isn't connected, so I can only chat a little. [happy] [nod]");
}

async function ask({ message, image, history }, config) {
  if (!config.backendUrl) return offline(message, config.name);
  try {
    const headers = { 'content-type': 'application/json' };
    const token = config.backendTokenEnv && process.env[config.backendTokenEnv];
    if (token) headers.authorization = `Bearer ${token}`;
    const res = await fetch(config.backendUrl, {
      method: 'POST', headers, body: JSON.stringify({ message, image, history }), signal: AbortSignal.timeout(60000),
    });
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    const text = await res.text();
    let data;
    try { data = JSON.parse(text); } catch { data = text; }
    return normalise(data);
  } catch (err) {
    return normalise(`I couldn't reach my brain (${err.message}). [sad]`);
  }
}

module.exports = { ask, normalise, offline };
