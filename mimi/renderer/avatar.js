// Procedural 3D chibi modelled on the reference picture. No external model files.
import * as THREE from '../node_modules/three/build/three.module.js';

const C = {
  skin: 0xfff0e8, hair: 0xfbf1ea, hairShade: 0xf1ded8, hoodie: 0xf4f1f4, trim: 0xe3dce4, strand: 0xcfaaa4, shine: 0xffffff,
  pink: 0xf09aa4, navy: 0x54668f, skirt: 0x8f9cc0, shoe: 0xd9929b, line: 0xa87874, white: 0xffffff,
};
const V = (x, y, z) => new THREE.Vector3(x, y, z);

const mats = new Map();
function toon(color) {
  if (!mats.has(color)) {
    const base = new THREE.Color(color).convertLinearToSRGB();
    const soft = color === C.skin;
    const shade = base.clone().multiply(new THREE.Color().setRGB(
      soft ? 0.99 : 0.95, soft ? 0.925 : 0.855, soft ? 0.915 : 0.865, THREE.LinearSRGBColorSpace));
    mats.set(color, new THREE.ShaderMaterial({
      side: THREE.DoubleSide,
      uniforms: { base: { value: base }, shade: { value: shade }, edge: { value: soft ? -0.12 : 0.22 } },
      vertexShader: `varying vec3 n;
        void main() { n = normalize(normalMatrix * normal); gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0); }`,
      fragmentShader: `uniform vec3 base; uniform vec3 shade; uniform float edge; varying vec3 n;
        void main() {
          vec3 m = normalize(n) * (gl_FrontFacing ? 1.0 : -1.0);
          float lit = smoothstep(0.02, 0.10, dot(m, normalize(vec3(-0.35, 0.55, 0.75))) - edge);
          vec3 c = mix(shade, base, lit);
          c = mix(c, vec3(1.0), 0.12 * smoothstep(0.35, 1.0, m.y));
          gl_FragColor = vec4(c, 1.0);
        }`,
    }));
  }
  return mats.get(color);
}
const outlineMat = new THREE.MeshBasicMaterial({ color: C.line, side: THREE.BackSide });
outlineMat.onBeforeCompile = (s) => {
  s.vertexShader = s.vertexShader.replace('#include <begin_vertex>',
    '#include <begin_vertex>\ntransformed += normalize(normal) * 0.013;');
};

function mesh(geo, color, parent, outline = true) {
  const m = new THREE.Mesh(geo, toon(color));
  if (outline) m.add(new THREE.Mesh(geo, outlineMat));
  parent.add(m);
  return m;
}
function ball(r, color, parent, pos, scale, outline = true) {
  const m = mesh(new THREE.SphereGeometry(r, 28, 20), color, parent, outline);
  if (pos) m.position.copy(pos);
  if (scale) m.scale.set(...scale);
  return m;
}

// Point on the (slightly squashed) head. az 0 = front, +az = screen right. pol 0 = crown.
function P(az, pol, r = 1) {
  return V(r * Math.sin(pol) * Math.sin(az) * 1.04, r * Math.cos(pol) * 0.97, r * Math.sin(pol) * Math.cos(az) * 0.98);
}

// Tapered, flattened strand along a curve: used for bangs, tails, ahoge and ears.
function lock(points, width, thick, color, parent, { profile, center = V(0, 0, 0), outline = true } = {}) {
  const curve = new THREE.CatmullRomCurve3(points);
  const N = 24, R = 12, pos = [], idx = [];
  const shape = profile || ((t) => Math.sin(Math.PI * (0.18 + 0.82 * t)) ** 0.7);
  for (let i = 0; i <= N; i++) {
    const t = i / N, p = curve.getPoint(t), T = curve.getTangent(t).normalize();
    const out = p.clone().sub(center);
    out.addScaledVector(T, -out.dot(T)).normalize();
    const B = new THREE.Vector3().crossVectors(T, out).normalize();
    const s = Math.max(shape(t), 0.02);
    for (let j = 0; j < R; j++) {
      const a = (j / R) * Math.PI * 2;
      const v = p.clone().addScaledVector(B, Math.cos(a) * width * s).addScaledVector(out, Math.sin(a) * thick * s);
      pos.push(v.x, v.y, v.z);
    }
  }
  for (let i = 0; i < N; i++) {
    for (let j = 0; j < R; j++) {
      const a = i * R + j, b = i * R + ((j + 1) % R), c = a + R, d = b + R;
      idx.push(a, c, b, b, c, d);
    }
  }
  for (const [ring, flip] of [[0, true], [N, false]]) {
    const p = curve.getPoint(ring / N), centre = pos.length / 3;
    pos.push(p.x, p.y, p.z);
    for (let j = 0; j < R; j++) {
      const a = ring * R + j, b = ring * R + ((j + 1) % R);
      idx.push(centre, flip ? a : b, flip ? b : a);
    }
  }
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', new THREE.Float32BufferAttribute(pos, 3));
  g.setIndex(idx);
  g.computeVertexNormals();
  return mesh(g, color, parent, outline);
}

function bow(color, parent, pos) {
  const g = new THREE.Group();
  g.position.copy(pos);
  for (const s of [-1, 1]) {
    lock([V(0, 0, 0), V(s * 0.17, 0.07, 0.03), V(s * 0.34, 0.04, 0)], 0.15, 0.06, color, g,
      { center: V(0, 0, -2), profile: (t) => 0.25 + 0.75 * Math.sin(Math.PI * Math.min(t * 0.85, 1)) });
    lock([V(0, -0.02, 0), V(s * 0.12, -0.2, 0.02), V(s * 0.16, -0.38, 0)], 0.065, 0.025, color, g,
      { center: V(0, 0, -2), profile: (t) => 0.6 + 0.4 * t });
  }
  ball(0.07, color, g, V(0, 0, 0.04));
  parent.add(g);
  return g;
}

/* ---------- face, painted on a canvas so expressions can change ---------- */
function makeFace(head) {
  const cv = document.createElement('canvas');
  cv.width = cv.height = 512;
  const ctx = cv.getContext('2d');
  const tex = new THREE.CanvasTexture(cv);
  tex.colorSpace = THREE.SRGBColorSpace;
  tex.anisotropy = 4;
  const phiLen = 2.2, thStart = Math.PI * 0.30, thLen = Math.PI * 0.55;
  const geo = new THREE.SphereGeometry(1.004, 48, 32, Math.PI / 2 - phiLen / 2, phiLen, thStart, thLen);
  const m = new THREE.Mesh(geo, new THREE.MeshBasicMaterial({ map: tex, transparent: true, depthWrite: false }));
  m.scale.set(1.04, 0.97, 0.98);
  head.add(m);

  const INK = '#6a3f45';
  const line = (w, color = INK) => { ctx.lineWidth = w; ctx.strokeStyle = color; ctx.lineCap = 'round'; ctx.lineJoin = 'round'; };
  const curve = (x0, y0, cx, cy, x1, y1) => { ctx.beginPath(); ctx.moveTo(x0, y0); ctx.quadraticCurveTo(cx, cy, x1, y1); ctx.stroke(); };
  const oval = (x, y, rx, ry, fill) => { ctx.beginPath(); ctx.ellipse(x, y, rx, ry, 0, 0, Math.PI * 2); ctx.fillStyle = fill; ctx.fill(); };
  function heart(x, y, s, fill) {
    ctx.beginPath(); ctx.moveTo(x, y + s);
    ctx.bezierCurveTo(x - s * 1.7, y - s * 0.2, x - s * 0.8, y - s * 1.3, x, y - s * 0.4);
    ctx.bezierCurveTo(x + s * 0.8, y - s * 1.3, x + s * 1.7, y - s * 0.2, x, y + s);
    ctx.fillStyle = fill; ctx.fill();
  }

  let last = '';
  function draw(f) {
    const key = [f.eyes, f.mouth, f.brows, f.blush, f.blink, f.talk, f.gx.toFixed(1), f.gy.toFixed(1)].join('|');
    if (key === last) return;
    last = key;
    ctx.clearRect(0, 0, 512, 512);
    const ey = 245, ex = [256 - 100, 256 + 100];

    // blush with the little hatch marks from the reference
    for (const [i, x] of [[0, 128], [1, 384]]) {
      const g = ctx.createRadialGradient(x, 320, 4, x, 320, 52);
      g.addColorStop(0, `rgba(255,128,120,${0.68 * f.blush})`);
      g.addColorStop(1, 'rgba(255,130,130,0)');
      oval(x, 320, 66, 38, g);
      line(3.5, `rgba(214,92,92,${0.75 * f.blush})`);
      for (let k = -2; k <= 2; k++) { ctx.beginPath(); ctx.moveTo(x + k * 12 + 6, 308); ctx.lineTo(x + k * 12 - 6, 330); ctx.stroke(); }
      void i;
    }

    for (let i = 0; i < 2; i++) {
      const x = ex[i], s = i === 0 ? -1 : 1;
      let eyes = f.eyes;
      if (f.blink && (eyes === 'open' || eyes === 'angry' || eyes === 'half')) eyes = 'sleep';
      line(13);
      if (eyes === 'happy') {                       // closed, gently curved lids
        curve(x - 46, ey + 12, x, ey - 30, x + 46, ey + 12);
        line(4, '#c58f8a'); curve(x - 30, ey - 34, x, ey - 50, x + 30, ey - 34); line(7);
        line(6); curve(x + s * 43, ey + 9, x + s * 54, ey + 9, x + s * 61, ey + 3);
        curve(x + s * 36, ey + 2, x + s * 46, ey - 3, x + s * 54, ey - 9);
      } else if (eyes === 'sleep') {
        curve(x - 38, ey, x, ey + 28, x + 38, ey);
        line(6); curve(x + s * 36, ey + 3, x + s * 46, ey + 10, x + s * 50, ey + 16);
      } else if (eyes === 'cry') {                  // squeezed  > <
        ctx.beginPath(); ctx.moveTo(x + s * 32, ey - 24); ctx.lineTo(x - s * 24, ey); ctx.lineTo(x + s * 32, ey + 24); ctx.stroke();
      } else if (eyes === 'surprised') {
        oval(x, ey, 36, 42, '#fff'); line(6); ctx.stroke();
        oval(x + f.gx * 8, ey + f.gy * 6, 16, 19, INK);
        oval(x + f.gx * 8 + 5, ey + f.gy * 6 - 7, 5, 5, '#fff');
      } else if (eyes === 'love') {
        heart(x, ey + 2, 34, '#ec5f83');
        oval(x - 14, ey - 14, 7, 7, '#fff');
      } else {
        const h = eyes === 'half' ? 0.55 : eyes === 'angry' ? 0.75 : 1;
        const top = ey - 42 * h + (1 - h) * 22;
        ctx.save();
        ctx.beginPath(); ctx.rect(x - 60, top, 120, 120); ctx.clip();
        const g = ctx.createLinearGradient(0, ey - 45, 0, ey + 45);
        g.addColorStop(0, '#5b3550'); g.addColorStop(0.55, '#a4627c'); g.addColorStop(1, '#f3b3a8');
        oval(x, ey, 34, 44, g);
        oval(x + f.gx * 7, ey + f.gy * 6 + 3, 16, 22, '#4a2a3e');
        oval(x + f.gx * 7 - 11, ey + f.gy * 6 - 17, 11, 13, '#fff');
        oval(x + f.gx * 7 + 13, ey + f.gy * 6 + 18, 6, 6, '#fff');
        ctx.restore();
        line(11); curve(x - 42, top + 7, x, top - 19, x + 42, top + 7);
        line(6); curve(x + s * 40, top + 5, x + s * 49, top + 1, x + s * 54, top - 8);
      }
      // brows
      if (f.brows !== 'none') {
        line(7, '#b08a80');
        const tilt = f.brows === 'angry' ? 20 : f.brows === 'sad' ? -18 : 0;
        const by = ey - 72 - (f.brows === 'up' ? 14 : 0);
        ctx.beginPath(); ctx.moveTo(x - s * 28, by + tilt); ctx.lineTo(x + s * 26, by - tilt * 0.4); ctx.stroke();
      }
    }

    // mouth
    let mouth = f.mouth;
    if (f.talk) mouth = f.talk === 1 ? 'o' : 'small';
    const my = 345;
    line(8);
    const filled = (path) => {
      ctx.beginPath(); path(); ctx.closePath();
      ctx.fillStyle = '#b4525e'; ctx.fill();
      ctx.save(); ctx.clip(); oval(256, my + 52, 34, 24, '#f4919a'); ctx.restore();
      ctx.beginPath(); path(); ctx.closePath(); line(7); ctx.stroke();
    };
    if (mouth === 'big') {
      filled(() => { ctx.moveTo(204, my - 12); ctx.quadraticCurveTo(256, my - 2, 308, my - 12); ctx.bezierCurveTo(308, my + 82, 204, my + 82, 204, my - 12); });
      ctx.fillStyle = '#fff'; ctx.beginPath(); ctx.moveTo(232, my - 4); ctx.quadraticCurveTo(256, my + 14, 280, my - 4); ctx.fill();
    } else if (mouth === 'wail') {
      filled(() => { ctx.moveTo(220, my + 36); ctx.bezierCurveTo(218, my - 28, 294, my - 28, 292, my + 36); ctx.quadraticCurveTo(256, my + 18, 220, my + 36); });
    } else if (mouth === 'o') {
      filled(() => ctx.ellipse(256, my + 12, 21, 26, 0, 0, Math.PI * 2));
    } else if (mouth === 'small') {
      filled(() => ctx.ellipse(256, my + 6, 16, 11, 0, 0, Math.PI * 2));
    } else if (mouth === 'frown') {
      curve(232, my + 16, 256, my - 8, 280, my + 16);
    } else if (mouth === 'pout') {
      ctx.beginPath(); ctx.moveTo(230, my + 10); ctx.lineTo(243, my); ctx.lineTo(256, my + 10); ctx.lineTo(269, my); ctx.lineTo(282, my + 10); ctx.stroke();
    } else {                                         // cat smile
      curve(226, my - 4, 242, my + 18, 256, my);
      curve(256, my, 270, my + 18, 286, my - 4);
    }
    tex.needsUpdate = true;
  }
  return { draw };
}

/* ---------- the character ---------- */
export function createAvatar() {
  const root = new THREE.Group();      // feet position
  const body = new THREE.Group();      // yaw / lean / squash
  const torso = new THREE.Group();     // pivot at the hips
  root.add(body);
  torso.position.y = 0.62;
  body.add(torso);

  // hoodie (heights are relative to the hips)
  const coat = new THREE.LatheGeometry(
    [[0.001, -0.02], [0.5, 0.0], [0.53, 0.1], [0.47, 0.4], [0.37, 0.7], [0.22, 0.86], [0.001, 0.9]].map(([x, y]) => new THREE.Vector2(x, y)), 32);
  mesh(coat, C.hoodie, torso).scale.z = 0.86;
  const hem = mesh(new THREE.TorusGeometry(0.5, 0.065, 10, 40), C.trim, torso);
  hem.rotation.x = Math.PI / 2; hem.position.y = 0.05; hem.scale.y = 0.86;
  const skirt = mesh(new THREE.CylinderGeometry(0.42, 0.55, 0.26, 32, 1, true), C.skirt, torso);
  skirt.position.y = -0.08; skirt.scale.z = 0.86;
  ball(0.36, C.hoodie, torso, V(0, 0.66, -0.33), [1.35, 0.8, 0.7]);                   // hood
  for (const s of [-1, 1]) {                                                          // drawstrings
    lock([V(s * 0.1, 0.78, 0.31), V(s * 0.12, 0.56, 0.43), V(s * 0.12, 0.3, 0.47)], 0.022, 0.022, C.trim, torso,
      { profile: () => 1, outline: false });
    ball(0.04, C.navy, torso, V(s * 0.12, 0.28, 0.47), [1, 1.6, 1], false);
  }
  for (const s of [-1, 1]) {
    lock([V(s * 0.33, 0.8, 0.12), V(s * 0.24, 0.7, 0.34), V(s * 0.03, 0.63, 0.42)], 0.1, 0.035, C.hoodie, torso, { center: V(0, 0.6, 0) });
  }
  lock([V(0, 0.6, 0.41), V(0, 0.35, 0.47), V(0, 0.1, 0.47)], 0.012, 0.012, C.line, torso, { profile: () => 1, outline: false });
  const badge = mesh(new THREE.TorusGeometry(0.045, 0.012, 8, 20), C.pink, torso, false);
  badge.position.set(0.24, 0.4, 0.42);
  badge.rotation.y = 0.5;

  // legs
  const legs = [-1, 1].map((s) => {
    const g = new THREE.Group();
    g.position.set(s * 0.22, 0.62, 0);
    body.add(g);
    mesh(new THREE.CapsuleGeometry(0.12, 0.3, 6, 16), C.skin, g).position.y = -0.24;
    mesh(new THREE.CylinderGeometry(0.135, 0.13, 0.16, 20), C.hoodie, g).position.y = -0.4;
    ball(0.17, C.shoe, g, V(0, -0.5, 0.06), [1, 0.72, 1.35]);
    return g;
  });

  // arms: two sleeve segments placed by a tiny IK solver
  const UP = V(0, 1, 0), L1 = 0.42, L2 = 0.42;
  const arms = [-1, 1].map((s) => {
    const upper = mesh(new THREE.CylinderGeometry(0.12, 0.15, 1, 18), C.hoodie, torso);
    const fore = mesh(new THREE.CylinderGeometry(0.19, 0.13, 1, 18), C.hoodie, torso);
    const elbow = ball(0.12, C.hoodie, torso, null, null, false);
    const cuff = mesh(new THREE.TorusGeometry(0.135, 0.045, 10, 24), C.trim, torso);
    const hand = new THREE.Group();
    torso.add(hand);
    ball(0.15, C.hoodie, hand, null, [1, 1.08, 0.95]);
    for (const k of [-1, 0, 1]) ball(0.045, C.skin, hand, V(k * 0.062, 0.135, 0.05), [1, 1.25, 1]);
    return { s, shoulder: V(s * 0.34, 0.68, 0), upper, fore, elbow, cuff, hand };
  });
  function segment(m, a, b) {
    const d = b.clone().sub(a), len = d.length();
    m.position.copy(a).addScaledVector(d, 0.5);
    m.scale.y = len;
    m.quaternion.setFromUnitVectors(UP, d.normalize());
  }
  function solveArm(arm, target) {
    const a = arm.shoulder, d = target.clone().sub(a);
    const dist = Math.max(d.length(), 0.12), dir = d.normalize();
    const stretch = Math.max(1, dist / (L1 + L2));
    const l1 = L1 * stretch, l2 = L2 * stretch;
    const x = Math.min((l1 * l1 - l2 * l2 + dist * dist) / (2 * dist), l1);
    const h = Math.sqrt(Math.max(l1 * l1 - x * x, 0));
    const pole = V(arm.s, -0.6, -0.4);
    pole.addScaledVector(dir, -pole.dot(dir)).normalize();
    const elbow = a.clone().addScaledVector(dir, x).addScaledVector(pole, h);
    const end = a.clone().addScaledVector(dir, dist);
    const foreDir = end.clone().sub(elbow).normalize();
    segment(arm.upper, a, elbow);
    segment(arm.fore, elbow, end);
    arm.elbow.position.copy(elbow);
    arm.cuff.position.copy(end);
    arm.cuff.quaternion.setFromUnitVectors(V(0, 0, 1), foreDir);
    arm.hand.position.copy(end).addScaledVector(foreDir, 0.06);
    arm.hand.quaternion.setFromUnitVectors(UP, foreDir);
  }

  /* head */
  const neck = new THREE.Group();
  neck.position.y = 0.8;
  torso.add(neck);
  const head = new THREE.Group();
  head.position.y = 0.92;
  head.scale.setScalar(1.09);
  neck.add(head);
  ball(1, C.skin, head, null, [1.04, 0.97, 0.98]);
  const face = makeFace(head);

  // hair shell: crown cap plus back and sides, leaving the face open
  const shell = (r, ps, pl, ts, tl, color) => {
    const m = mesh(new THREE.SphereGeometry(r, 48, 24, ps, pl, ts, tl), color, head);
    m.scale.set(1.04, 0.97, 0.98);
    return m;
  };
  shell(1.07, 0, Math.PI * 2, 0, Math.PI * 0.27, C.hair);
  shell(1.065, Math.PI / 2 + 1.12, Math.PI * 2 - 2.24, Math.PI * 0.2, Math.PI * 0.52, C.hair);

  // bangs: [start azimuth, mid azimuth, end azimuth, end polar, width]
  for (const [a0, a1, a2, end, w] of [
    [-0.15, -0.75, -1.02, 1.82, 0.23], [0.0, -0.45, -0.62, 1.36, 0.22], [0.1, -0.12, -0.27, 1.38, 0.22],
    [0.12, 0.13, 0.04, 1.43, 0.2], [0.22, 0.45, 0.36, 1.34, 0.22], [0.3, 0.75, 0.72, 1.4, 0.23], [0.35, 0.95, 1.08, 1.8, 0.23],
  ]) {
    lock([P(a0, 0.28, 1.04), P((a0 + a1) / 2, 0.68, 1.12), P(a1, 1.02, 1.12), P(a2, end, 1.07)], w, 0.07, C.hair, head);
  }
  // side locks framing the face
  for (const s of [-1, 1]) {
    lock([P(s * 1.05, 0.7, 1.05), P(s * 1.2, 1.4, 1.12), P(s * 1.02, 2.05, 1.12), P(s * 0.85, 2.5, 1.2)], 0.2, 0.09, C.hair, head);
    lock([P(s * 1.5, 0.8, 1.04), P(s * 1.6, 1.6, 1.14), P(s * 1.75, 2.25, 1.14), P(s * 1.55, 2.65, 1.3)], 0.3, 0.11, C.hairShade, head);
  }
  for (const a of [2.3, 2.75, Math.PI, 3.53, 3.98]) {                                  // back fringe
    lock([P(a, 0.9, 1.0), P(a, 1.6, 1.09), P(a, 2.25, 1.03)], 0.34, 0.1, C.hairShade, head);
  }

  // drawn strand lines and a broken ring of shine
  const flat = (color) => new THREE.MeshBasicMaterial({ color });
  const stroke = (points, w, material) => {
    const m = lock(points, w, w, C.strand, head, { outline: false, profile: (t) => Math.max(Math.sin(Math.PI * t), 0.05) });
    m.material = material;
  };
  const strandMat = flat(C.strand), shineMat = flat(C.shine);
  for (const [a0, a1, from, to] of [
    [-0.2, -0.78, 0.3, 1.25], [0.05, -0.2, 0.42, 1.12], [0.12, 0.2, 0.5, 1.15], [0.3, 0.68, 0.38, 1.12],
    [-0.7, -1.18, 0.45, 1.3], [0.8, 1.2, 0.5, 1.35],
  ]) stroke([P(a0, from, 1.15), P((a0 + a1) / 2, (from + to) / 2, 1.2), P(a1, to, 1.17)], 0.008, strandMat);
  for (const [a, span] of [[-0.78, 0.13], [-0.47, 0.07], [-0.16, 0.14], [0.2, 0.05], [0.42, 0.09]]) {
    stroke([P(a - span, 0.95, 1.19), P(a, 0.9, 1.2), P(a + span, 0.95, 1.19)], 0.017, shineMat);
  }
  for (const s of [-1, 1]) {                                                          // loose wisps
    lock([P(s * 0.95, 0.9, 1.12), P(s * 1.12, 1.6, 1.22), P(s * 0.82, 2.1, 1.2), P(s * 0.66, 2.22, 1.17)], 0.05, 0.025, C.hair, head);
    lock([P(s * 1.55, 1.2, 1.1), P(s * 1.7, 1.85, 1.28), P(s * 1.9, 2.2, 1.34), P(s * 2.0, 2.2, 1.5)], 0.07, 0.03, C.hair, head);
  }
  lock([P(-0.05, 0.4, 1.08), P(0.1, 0.95, 1.18), P(-0.04, 1.52, 1.09)], 0.065, 0.03, C.hair, head);

  // ahoge
  const ahoge = new THREE.Group();
  ahoge.position.set(0, 1.0, 0.1);
  head.add(ahoge);
  lock([V(0, 0, 0), V(-0.06, 0.26, 0.02), V(0.12, 0.42, 0.03), V(0.36, 0.32, 0.04)], 0.075, 0.035, C.hair, ahoge,
    { center: V(0.1, 0.1, -2), profile: (t) => 1 - 0.9 * t });

  // floppy white ears
  const ears = [-1, 1].map((s) => {
    const g = new THREE.Group();
    g.position.copy(P(s * 1.38, 0.74, 1.04));
    head.add(g);
    const o = { center: V(0, 0, -3) };
    lock([V(0, 0, 0), V(s * 0.34, 0.1, 0), V(s * 0.6, -0.18, 0.02), V(s * 0.66, -0.52, 0.04)], 0.19, 0.07, C.white, g, o);
    lock([V(s * 0.06, 0.07, 0.04), V(s * 0.24, 0.3, 0.04), V(s * 0.45, 0.36, 0.03)], 0.1, 0.045, C.white, g, o);
    return g;
  });

  // low twin tails with a pink bow (left) and a navy bow (right)
  const tails = [-1, 1].map((s) => {
    const g = new THREE.Group();
    g.position.set(s * 0.82, -0.6, -0.12);
    head.add(g);
    const c = V(-s * 1.5, -0.4, 0);
    lock([V(-s * 0.1, 0.12, 0), V(s * 0.2, -0.22, 0.06), V(s * 0.3, -0.7, 0.1), V(s * 0.52, -1.08, 0.12)], 0.24, 0.18, C.hair, g, { center: c });
    lock([V(0, 0, -0.05), V(s * 0.38, -0.3, -0.02), V(s * 0.55, -0.64, 0), V(s * 0.76, -0.7, 0.02)], 0.12, 0.1, C.hairShade, g, { center: c });
    bow(s < 0 ? C.pink : C.navy, g, V(s * 0.1, -0.1, 0.27));
    return g;
  });

  // pink cross clip and the thin silver pin
  const clip = new THREE.Group();
  clip.position.copy(P(0.72, 0.78, 1.17));
  clip.lookAt(clip.position.clone().multiplyScalar(2));
  head.add(clip);
  for (const a of [0.55, 2.2, 3.7, 5.35]) {
    const petal = ball(0.1, C.pink, clip, V(Math.cos(a) * 0.1, Math.sin(a) * 0.1, 0), [1.35, 0.7, 0.4]);
    petal.rotation.z = a;
  }
  ball(0.045, C.white, clip, V(0, 0, 0.04), null, false);
  lock([P(0.28, 0.82, 1.2), P(0.45, 0.88, 1.21), P(0.6, 0.94, 1.19)], 0.022, 0.02, 0xaab4c4, head, { profile: () => 1, outline: false });

  // tear drops
  const tearMat = new THREE.MeshBasicMaterial({ color: 0x74c4f4, transparent: true, opacity: 0.9 });
  const tears = Array.from({ length: 12 }, (_, i) => {
    const t = new THREE.Mesh(new THREE.SphereGeometry(0.07, 10, 8), tearMat);
    t.scale.set(1, 1.5, 0.7);
    t.visible = false;
    head.add(t);
    return { t, s: i % 2 ? 1 : -1, phase: Math.floor(i / 2) / 6 };
  });
  function updateTears(time, on) {
    for (const d of tears) {
      d.t.visible = on;
      if (!on) continue;
      const k = (time * 1.3 + d.phase) % 1;
      d.t.position.set(d.s * (0.43 + k * 0.75), -0.12 + k * 0.5 - k * k * 1.5, 0.95 + k * 0.15);
    }
  }

  return { root, body, torso, neck, head, legs, arms, solveArm, tails, ears, ahoge, face, updateTears };
}

/* ---------- animation ---------- */
const LOOK = {
  neutral:   { eyes: 'open', mouth: 'cat', brows: 'none', blush: 0.7 },
  happy:     { eyes: 'happy', mouth: 'big', brows: 'none', blush: 1 },
  love:      { eyes: 'love', mouth: 'big', brows: 'none', blush: 1.3 },
  sad:       { eyes: 'half', mouth: 'frown', brows: 'sad', blush: 0.4 },
  cry:       { eyes: 'cry', mouth: 'wail', brows: 'sad', blush: 1.1 },
  angry:     { eyes: 'angry', mouth: 'pout', brows: 'angry', blush: 1.2 },
  surprised: { eyes: 'surprised', mouth: 'o', brows: 'up', blush: 0.6 },
  curious:   { eyes: 'open', mouth: 'small', brows: 'up', blush: 0.7 },
  sleepy:    { eyes: 'half', mouth: 'small', brows: 'none', blush: 0.6 },
  asleep:    { eyes: 'sleep', mouth: 'small', brows: 'none', blush: 0.8 },
};
export const EMOTIONS = Object.keys(LOOK);

export function createAnimator(avatar) {
  const cur = {};
  let blinkAt = 2, blinkEnd = 0;
  const damp = (key, target, rate, dt) => {
    if (cur[key] === undefined) cur[key] = target;
    cur[key] += (target - cur[key]) * (1 - Math.exp(-rate * dt));
    return cur[key];
  };

  // s: { t, dt, pose, emotion, gesture, gestureT, talking, yaw, gaze:{x,y}, walkSpeed, swing }
  return function update(s) {
    const { t, dt, pose, emotion, gesture, gestureT } = s;
    const breathe = Math.sin(t * 2.2);
    const p = {
      y: 0, torsoY: 0.62 + breathe * 0.008, lean: 0, roll: 0, headX: 0, headY: 0, headZ: Math.sin(t * 0.7) * 0.025,
      legL: 0, legR: 0, legZ: 0,
      lx: -0.58, ly: 0.08 + breathe * 0.01, lz: 0.16, rx: 0.58, ry: 0.08 + breathe * 0.01, rz: 0.16,
      yaw: s.yaw, squash: 1 + breathe * 0.006, ear: 0, tail: 0,
    };
    const hands = (x, y, z) => { p.lx = -x; p.rx = x; p.ly = p.ry = y; p.lz = p.rz = z; };

    if (pose === 'walk') {
      const w = t * 9 * (s.walkSpeed || 1);
      p.legL = Math.sin(w) * 0.65; p.legR = -p.legL;
      p.y = Math.abs(Math.cos(w)) * 0.09;
      p.roll = Math.sin(w) * 0.055; p.lean = 0.09;
      p.lz = 0.1 - Math.sin(w) * 0.36; p.rz = 0.1 + Math.sin(w) * 0.36;
      p.ly = p.ry = 0.16;
      p.tail = Math.sin(w * 2) * 0.08; p.ear = Math.sin(w * 2) * 0.1;
    } else if (pose === 'sit' || pose === 'sleep') {
      p.y = -0.43; p.legL = p.legR = -1.5; p.legZ = 0.14;
      hands(0.4, 0.04, 0.42);
      if (pose === 'sleep') {
        const b = Math.sin(t * 1.5);
        p.lean = 0.06; p.headX = 0.2 + b * 0.035; p.headZ = 0.24; p.squash = 1 + b * 0.018;
        hands(0.18, 0.05, 0.48); p.ear = -0.2;
      }
    } else if (pose === 'held') {
      p.legL = Math.sin(t * 7) * 0.3; p.legR = -p.legL;
      hands(0.82, 0.5 + Math.sin(t * 8) * 0.05, 0.15);
      p.roll = s.swing || 0; p.tail = -(s.swing || 0) * 0.6;
    } else if (pose === 'fall') {
      p.legL = -0.5; p.legR = 0.3; hands(0.9, 0.95, 0.1); p.tail = 0.55; p.ear = 0.5;
    }

    if (emotion === 'cry' && pose !== 'walk' && pose !== 'held') {
      p.y = -0.36; p.legL = p.legR = -1.45; p.legZ = 0.24;
      const sob = Math.sin(t * 13);
      p.lean = 0.07; p.headX = 0.08 + sob * 0.025; p.squash = 1 + sob * 0.014;
      p.lx = -0.46 - sob * 0.03; p.rx = 0.46 + sob * 0.03; p.ly = p.ry = 1.2 + sob * 0.04; p.lz = p.rz = 1.12;
      p.ear = -0.35;
    } else if (pose === 'stand') {
      if (emotion === 'happy') { p.y = Math.abs(Math.sin(t * 6)) * 0.07; hands(0.2, 0.72, 0.64); p.headZ = Math.sin(t * 3) * 0.09; }
      if (emotion === 'love') { hands(0.13, 0.74, 0.66); p.headZ = Math.sin(t * 2.4) * 0.13; p.roll = Math.sin(t * 2.4) * 0.05; }
      if (emotion === 'angry') { hands(0.68, 0.16, -0.1); p.lean = 0.08; p.headX = 0.08; p.legR = Math.max(0, Math.sin(t * 10)) * -0.4; p.roll = Math.sin(t * 28) * 0.012; }
      if (emotion === 'sad') { hands(0.42, 0.02, 0.2); p.headX = 0.2; p.lean = 0.07; p.ear = -0.35; }
      if (emotion === 'surprised') { hands(0.7, 0.8, 0.4); p.lean = -0.08; p.ear = 0.4; }
      if (emotion === 'curious') { p.headZ = 0.22; p.rx = 0.3; p.ry = 0.72; p.rz = 0.78; }
      if (emotion === 'sleepy') { p.headX = 0.1 + Math.sin(t * 1.4) * 0.08; p.ear = -0.2; }
    }

    if (gesture === 'wave') { p.rx = 1.22 + Math.sin(gestureT * 11) * 0.2; p.ry = 1.05; p.rz = 0.85; p.headZ = -0.1; }
    if (gesture === 'nod') p.headX += Math.abs(Math.sin(gestureT * 7)) * 0.24;
    if (gesture === 'shake') p.headY += Math.sin(gestureT * 10) * 0.4;
    if (gesture === 'jump') { const k = Math.abs(Math.sin(gestureT * 5.5)); p.y = k * 0.38; hands(1.22, 1.12, 0.8); p.squash = 0.95 + k * 0.08; p.tail = k * 0.3; }
    if (gesture === 'dance') {
      const ph = s.dancePhase !== undefined ? s.dancePhase * 1.4 : gestureT * 7;   // music: tempo follows the song
      const beat = s.beat || 0, amp = s.dancePhase !== undefined ? 0.7 + (s.energy || 0) * 0.6 : 1;
      const b = Math.sin(ph);
      p.roll = b * 0.14 * amp; p.yaw = Math.sin(ph / 2) * 0.5; p.y = Math.abs(b) * 0.14 * amp + beat * 0.1;
      p.lx = -0.85; p.rx = 0.85; p.ly = 0.55 + b * 0.5 * amp + beat * 0.25; p.ry = 0.55 - b * 0.5 * amp + beat * 0.25; p.lz = p.rz = 0.3;
      p.headZ = Math.sin(ph) * 0.1; p.tail = Math.sin(ph * 2) * 0.2; p.ear = beat * 0.25;
      if (s.dancePhase !== undefined) p.squash = 0.97 + beat * 0.05;
    }
    if (gesture === 'eat') {
      const c = Math.sin(gestureT * 14);
      hands(0.11, 0.72 + c * 0.02, 0.8); p.headX = 0.06 + c * 0.03;
    }

    const R = 12;
    const a = avatar;
    a.body.position.y = damp('y', p.y, 18, dt);
    a.body.rotation.y = damp('yaw', p.yaw, 8, dt);
    a.body.rotation.z = damp('roll', p.roll, R, dt);
    const sq = damp('sq', p.squash, 14, dt);
    a.body.scale.set(2 - sq, sq, 2 - sq);
    a.torso.position.y = p.torsoY;
    a.torso.rotation.x = damp('lean', p.lean, R, dt);
    a.neck.rotation.x = damp('hx', p.headX - s.gaze.y * 0.1, R, dt);
    a.neck.rotation.y = damp('hy', p.headY + s.gaze.x * 0.32, R, dt);
    a.neck.rotation.z = damp('hz', p.headZ, 7, dt);
    a.legs[0].rotation.x = damp('legL', p.legL, 20, dt);
    a.legs[1].rotation.x = damp('legR', p.legR, 20, dt);
    a.legs[0].rotation.y = -damp('legZ', p.legZ, R, dt);
    a.legs[1].rotation.y = cur.legZ;
    for (const [i, k] of [[0, 'l'], [1, 'r']]) {
      a.solveArm(a.arms[i], V(damp(k + 'x', p[k + 'x'], R, dt), damp(k + 'y', p[k + 'y'], R, dt), damp(k + 'z', p[k + 'z'], R, dt)));
    }
    const tail = damp('tail', p.tail, 7, dt);
    const ear = damp('ear', p.ear, 7, dt);
    for (const [i, sign] of [[0, -1], [1, 1]]) {
      a.tails[i].rotation.z = sign * (tail + Math.sin(t * 1.8 + i) * 0.03);
      a.tails[i].rotation.x = Math.sin(t * 1.4 + i * 2) * 0.03;
      a.ears[i].rotation.z = sign * (ear + Math.sin(t * 2.1) * 0.04);
    }
    a.ahoge.rotation.z = Math.sin(t * 2.6) * 0.1 + tail * 0.5;

    if (t > blinkAt) { blinkEnd = t + 0.13; blinkAt = t + 2 + Math.random() * 3.5; }
    let look = LOOK[emotion] || LOOK.neutral;
    if (emotion === 'neutral' && !gesture && pose !== 'walk' && t % 11 < 5) look = { ...look, eyes: 'happy' };
    a.face.draw({
      ...look, blink: t < blinkEnd, gx: s.gaze.x, gy: -s.gaze.y,
      talk: gesture === 'eat' ? (Math.floor(t * 8) % 2 ? 2 : 1) : s.talking ? Math.floor(t * 9) % 3 : 0,
    });
    a.updateTears(t, emotion === 'cry');
  };
}

export function createStage(canvas) {
  const renderer = new THREE.WebGLRenderer({ canvas, alpha: true, antialias: true });
  renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
  const scene = new THREE.Scene();
  scene.add(new THREE.HemisphereLight(0xffffff, 0xf3d9d4, 1.5));
  const sun = new THREE.DirectionalLight(0xffffff, 1.1);
  sun.position.set(-2, 4, 5);
  scene.add(sun);
  const camera = new THREE.PerspectiveCamera(18, 1, 0.1, 100);
  const shadow = new THREE.Mesh(new THREE.CircleGeometry(0.8, 32),
    new THREE.MeshBasicMaterial({ color: 0x40303a, transparent: true, opacity: 0.16, depthWrite: false }));
  shadow.rotation.x = -Math.PI / 2;
  shadow.scale.y = 0.6;
  scene.add(shadow);
  const avatar = createAvatar();
  scene.add(avatar.root);
  return {
    avatar, shadow,
    resize(w, h) {
      renderer.setSize(w, h, false);
      canvas.style.width = w + 'px'; canvas.style.height = h + 'px';
      camera.aspect = w / h;
      // frame 5.1 world units tall, feet near the bottom edge
      const dist = 2.55 / Math.tan(THREE.MathUtils.degToRad(9));
      camera.position.set(0, 2.32 + dist * 0.07, dist);
      camera.lookAt(0, 2.32, 0);
      camera.updateProjectionMatrix();
    },
    render() { renderer.render(scene, camera); },
  };
}
