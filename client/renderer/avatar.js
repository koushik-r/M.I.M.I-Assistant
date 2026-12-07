import * as THREE from 'three';

const C = {
  skin: 0xfff0e8, hair: 0xfbf1ea, hairShade: 0xf1ded8, hoodie: 0xf4f1f4, trim: 0xe3dce4, strand: 0xcfaaa4, shine: 0xffffff,
  pink: 0xf09aa4, navy: 0x54668f, skirt: 0x8f9cc0, shoe: 0xd9929b, line: 0xa87874, white: 0xffffff, tip: 0xf8cdc0, tipShade: 0xefb2a8,
};
const V = (x, y, z) => new THREE.Vector3(x, y, z);

const mats = new Map();
/* `tip` (optional) fades a strand into a second colour toward its far end, using the per-vertex
   `tip` attribute that lock() writes (0 at the root, 1 at the tip). */
function toon(color, tip) {
  const key = tip === undefined ? color : `${color}|${tip}`;
  if (!mats.has(key)) {
    const soft = color === C.skin;
    const k = new THREE.Color().setRGB(soft ? 0.99 : 0.95, soft ? 0.925 : 0.855, soft ? 0.915 : 0.865, THREE.LinearSRGBColorSpace);
    const base = new THREE.Color(color).convertLinearToSRGB();
    const shade = base.clone().multiply(k);
    const tipBase = new THREE.Color(tip ?? color).convertLinearToSRGB();
    const tipShade = tipBase.clone().multiply(k);
    mats.set(key, new THREE.ShaderMaterial({
      side: THREE.DoubleSide,
      uniforms: {
        base: { value: base }, shade: { value: shade }, tipBase: { value: tipBase }, tipShade: { value: tipShade },
        edge: { value: soft ? -0.12 : 0.22 }, tipOn: { value: tip === undefined ? 0 : 1 },
      },
      vertexShader: `attribute float tip; varying vec3 n; varying float vTip;
        void main() { n = normalize(normalMatrix * normal); vTip = tip; gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0); }`,
      fragmentShader: `uniform vec3 base; uniform vec3 shade; uniform vec3 tipBase; uniform vec3 tipShade; uniform float edge; uniform float tipOn;
        varying vec3 n; varying float vTip;
        void main() {
          vec3 m = normalize(n) * (gl_FrontFacing ? 1.0 : -1.0);
          float lit = smoothstep(0.02, 0.10, dot(m, normalize(vec3(-0.35, 0.55, 0.75))) - edge);
          float f = tipOn * smoothstep(0.45, 1.0, vTip);
          vec3 c = mix(mix(shade, tipShade, f), mix(base, tipBase, f), lit);
          c = mix(c, vec3(1.0), 0.12 * smoothstep(0.35, 1.0, m.y));
          gl_FragColor = vec4(c, 1.0);
        }`,
    }));
  }
  return mats.get(key);
}
/* Silhouette outline (inverted hull). The hull is grown in view space, so the line is the same
   width on every part no matter how the mesh is scaled, squashed or bent by the rig. `outline`
   is true for the default width, a number for a custom width, or false for none. */
const OUTLINE_W = 0.014;
const outlines = new Map();
const LINE_TINT = { [C.navy]: 0x34416b, [C.skirt]: 0x5b6994, [C.pink]: 0xc9626f, [C.shoe]: 0xb86c78 };   // coloured parts get a line in their own hue
function outlineFor(width, line = C.line) {
  const key = `${width}|${line}`;
  if (!outlines.has(key)) {
    outlines.set(key, new THREE.ShaderMaterial({
      side: THREE.BackSide,
      uniforms: { color: { value: new THREE.Color(line).convertLinearToSRGB() }, width: { value: width } },
      vertexShader: `uniform float width;
        void main() {
          vec4 mv = modelViewMatrix * vec4(position, 1.0);
          vec3 n = normalize(normalMatrix * normal);
          mv.xy += n.xy * width;
          mv.z -= width * 0.5;
          gl_Position = projectionMatrix * mv;
        }`,
      fragmentShader: `uniform vec3 color; void main() { gl_FragColor = vec4(color, 1.0); }`,
    }));
  }
  return outlines.get(key);
}

function mesh(geo, color, parent, outline = true, tip) {
  const m = new THREE.Mesh(geo, toon(color, tip));
  if (outline) m.add(new THREE.Mesh(geo, outlineFor(outline === true ? OUTLINE_W : outline, LINE_TINT[color])));
  parent.add(m);
  return m;
}
function ball(r, color, parent, pos, scale, outline = true) {
  const m = mesh(new THREE.SphereGeometry(r, 28, 20), color, parent, outline);
  if (pos) m.position.copy(pos);
  if (scale) m.scale.set(...scale);
  return m;
}

function P(az, pol, r = 1) {
  return V(r * Math.sin(pol) * Math.sin(az) * 1.04, r * Math.cos(pol) * 0.97, r * Math.sin(pol) * Math.cos(az) * 0.98);
}

function lock(points, width, thick, color, parent, { profile, center = V(0, 0, 0), outline = true, tip } = {}) {
  const curve = new THREE.CatmullRomCurve3(points);
  const N = 24, R = 12, pos = [], idx = [], along = [];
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
      pos.push(v.x, v.y, v.z); along.push(t);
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
    pos.push(p.x, p.y, p.z); along.push(ring / N);
    for (let j = 0; j < R; j++) {
      const a = ring * R + j, b = ring * R + ((j + 1) % R);
      idx.push(centre, flip ? a : b, flip ? b : a);
    }
  }
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', new THREE.Float32BufferAttribute(pos, 3));
  g.setAttribute('tip', new THREE.Float32BufferAttribute(along, 1));
  g.setIndex(idx);
  g.computeVertexNormals();
  return mesh(g, color, parent, outline, tip);
}

function bow(color, parent, pos) {
  const g = new THREE.Group();
  g.position.copy(pos);
  for (const s of [-1, 1]) {
    lock([V(0, 0, 0), V(s * 0.17, 0.07, 0.03), V(s * 0.34, 0.04, 0)], 0.15, 0.06, color, g,
      { center: V(0, 0, -2), outline: 0.009, profile: (t) => 0.25 + 0.75 * Math.sin(Math.PI * Math.min(t * 0.85, 1)) });
    lock([V(0, -0.02, 0), V(s * 0.12, -0.2, 0.02), V(s * 0.16, -0.38, 0)], 0.065, 0.025, color, g,
      { center: V(0, 0, -2), outline: 0.009, profile: (t) => 0.6 + 0.4 * t });
  }
  ball(0.07, color, g, V(0, 0, 0.04), null, 0.009);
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
      line(10);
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
      if (f.brows !== 'none') {
        line(7, '#b08a80');
        const tilt = f.brows === 'angry' ? 20 : f.brows === 'sad' ? -18 : 0;
        const by = ey - 72 - (f.brows === 'up' ? 14 : 0);
        ctx.beginPath(); ctx.moveTo(x - s * 28, by + tilt); ctx.lineTo(x + s * 26, by - tilt * 0.4); ctx.stroke();
      }
    }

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
    } else if (mouth === 'smile') {                   // small open smile with a tongue
      filled(() => { ctx.moveTo(222, my - 8); ctx.quadraticCurveTo(256, my + 2, 290, my - 8); ctx.bezierCurveTo(288, my + 50, 224, my + 50, 222, my - 8); });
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
  /* Skeleton. A real bone hierarchy with the same humanoid names the VRM path uses:
       root (feet) > body (yaw / roll / squash / bounce) > hips
         hips > spine > neck > head > ears / tails / ahoge
                spine > upperArm > lowerArm > hand
         hips > upperLeg > lowerLeg > foot
     Every mesh below hangs off one of these bones, and the animator only ever moves bones. */
  const root = new THREE.Group();      // feet position
  const body = new THREE.Group();      // yaw / lean / squash
  root.add(body);
  const bones = {};
  const bone = (name, parent, x = 0, y = 0, z = 0) => {
    const b = new THREE.Bone();
    b.name = name;
    b.position.set(x, y, z);
    parent.add(b);
    bones[name] = b;
    return b;
  };
  const hips = bone('hips', body, 0, 0.62, 0);
  const torso = bone('spine', hips);   // pivot at the hips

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

  /* legs: upperLeg (hip) > lowerLeg (knee) > foot (ankle). Index 0 is the character's right (-x). */
  const legs = [], knees = [], feet = [];
  for (const s of [-1, 1]) {
    const n = s > 0 ? 'left' : 'right';
    const hip = bone(`${n}UpperLeg`, hips, s * 0.22, 0, 0);
    const knee = bone(`${n}LowerLeg`, hip, 0, -0.26, 0);
    const foot = bone(`${n}Foot`, knee, 0, -0.24, 0);
    mesh(new THREE.CapsuleGeometry(0.12, 0.12, 6, 16), C.skin, hip).position.y = -0.14;     // thigh
    ball(0.12, C.skin, knee);                                                               // knee
    mesh(new THREE.CapsuleGeometry(0.12, 0.08, 6, 16), C.skin, knee).position.y = -0.12;    // shin
    mesh(new THREE.CylinderGeometry(0.135, 0.13, 0.16, 20), C.hoodie, knee).position.y = -0.14;
    ball(0.17, C.shoe, foot, V(0, 0, 0.06), [1, 0.72, 1.35]);
    legs.push(hip); knees.push(knee); feet.push(foot);
  }

  /* arms: upperArm (shoulder) > lowerArm (elbow) > hand. The arm is solved with two-bone IK in
     spine space, then written back as plain bone rotations; the bones stretch when the hand is
     out of reach (lowerArm / hand slide along their parent's axis, nothing is scaled). */
  const UP = V(0, 1, 0), L1 = 0.42, L2 = 0.42;
  const arms = [-1, 1].map((s) => {
    const n = s > 0 ? 'left' : 'right';
    const shoulder = V(s * 0.34, 0.68, 0);
    const upperArm = bone(`${n}UpperArm`, torso, shoulder.x, shoulder.y, shoulder.z);
    const lowerArm = bone(`${n}LowerArm`, upperArm, 0, L1, 0);
    const hand = bone(`${n}Hand`, lowerArm, 0, L2 + 0.06, 0);
    const upper = mesh(new THREE.CylinderGeometry(0.12, 0.15, 1, 18), C.hoodie, upperArm);
    const fore = mesh(new THREE.CylinderGeometry(0.19, 0.13, 1, 18), C.hoodie, lowerArm);
    const elbow = ball(0.12, C.hoodie, lowerArm, null, null, false);
    const cuff = mesh(new THREE.TorusGeometry(0.135, 0.045, 10, 24), C.trim, lowerArm);
    cuff.quaternion.setFromUnitVectors(V(0, 0, 1), UP);
    ball(0.15, C.hoodie, hand, null, [1, 1.08, 0.95]);
    for (const k of [-1, 0, 1]) ball(0.045, C.skin, hand, V(k * 0.062, 0.135, 0.05), [1, 1.25, 1], 0.009);
    return { s, shoulder, upperArm, lowerArm, upper, fore, elbow, cuff, hand };
  });
  const q1 = new THREE.Quaternion(), q2 = new THREE.Quaternion(), M = new THREE.Matrix4();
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
    const upDir = elbow.clone().sub(a), foreDir = end.clone().sub(elbow);
    const len1 = upDir.length(), len2 = foreDir.length();
    // Both bones share one roll, taken from the elbow's bend plane. (setFromUnitVectors picks an
    // arbitrary roll that flips as an arm swings through straight-down, which made the hand pop.)
    const frame = (y, out) => {
      const z = pole.clone().negate();
      z.addScaledVector(y, -z.dot(y));
      if (z.lengthSq() < 1e-6) z.set(0, 0, 1).addScaledVector(y, -y.z);
      z.normalize();
      return out.setFromRotationMatrix(M.makeBasis(new THREE.Vector3().crossVectors(y, z), y, z));
    };
    frame(upDir.normalize(), q1);
    frame(foreDir.normalize(), q2);
    arm.upperArm.quaternion.copy(q1);
    arm.lowerArm.quaternion.copy(q1).invert().multiply(q2);      // lowerArm is relative to upperArm
    arm.lowerArm.position.y = len1;
    arm.upper.scale.y = len1; arm.upper.position.y = len1 / 2;
    arm.fore.scale.y = len2; arm.fore.position.y = len2 / 2;
    arm.cuff.position.y = len2;
    arm.hand.position.y = len2 + 0.06;
  }

  /* head */
  const neck = bone('neck', torso, 0, 0.8, 0);
  const head = bone('head', neck, 0, 0.92, 0);
  head.scale.setScalar(1.09);
  ball(1, C.skin, head, null, [1.04, 0.97, 0.98]);
  const face = makeFace(head);

  const shell = (r, ps, pl, ts, tl, color) => {
    const m = mesh(new THREE.SphereGeometry(r, 48, 24, ps, pl, ts, tl), color, head);
    m.scale.set(1.04, 0.97, 0.98);
    return m;
  };
  shell(1.07, 0, Math.PI * 2, 0, Math.PI * 0.27, C.hair);
  shell(1.065, Math.PI / 2 + 1.12, Math.PI * 2 - 2.24, Math.PI * 0.2, Math.PI * 0.52, C.hair);

  for (const [a0, a1, a2, end, w] of [
    [-0.15, -0.75, -1.02, 1.82, 0.23], [0.0, -0.45, -0.62, 1.36, 0.22], [0.1, -0.12, -0.27, 1.38, 0.22],
    [0.12, 0.13, 0.04, 1.43, 0.2], [0.22, 0.45, 0.36, 1.34, 0.22], [0.3, 0.75, 0.72, 1.4, 0.23], [0.35, 0.95, 1.08, 1.8, 0.23],
  ]) {
    lock([P(a0, 0.28, 1.04), P((a0 + a1) / 2, 0.68, 1.12), P(a1, 1.02, 1.12), P(a2, end, 1.07)], w, 0.07, C.hair, head);
  }
  for (const s of [-1, 1]) {
    lock([P(s * 1.05, 0.7, 1.05), P(s * 1.2, 1.4, 1.12), P(s * 1.02, 2.05, 1.12), P(s * 0.85, 2.5, 1.2)], 0.2, 0.09, C.hair, head);
    lock([P(s * 1.5, 0.8, 1.04), P(s * 1.6, 1.6, 1.14), P(s * 1.75, 2.25, 1.14), P(s * 1.55, 2.65, 1.3)], 0.3, 0.11, C.hairShade, head, { tip: C.tip });
  }
  for (const a of [2.3, 2.75, Math.PI, 3.53, 3.98]) {                                  // back fringe
    lock([P(a, 0.9, 1.0), P(a, 1.6, 1.09), P(a, 2.25, 1.03)], 0.34, 0.1, C.hairShade, head, { tip: C.tip });
  }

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

  const ahoge = bone('ahoge', head, 0, 1.0, 0.1);
  lock([V(0, 0, 0), V(-0.06, 0.26, 0.02), V(0.12, 0.42, 0.03), V(0.36, 0.32, 0.04)], 0.075, 0.035, C.hair, ahoge,
    { center: V(0.1, 0.1, -2), profile: (t) => 1 - 0.9 * t });

  const ears = [-1, 1].map((s) => {
    const g = bone(s > 0 ? 'earLeft' : 'earRight', head);
    g.position.copy(P(s * 1.38, 0.74, 1.04));
    const o = { center: V(0, 0, -3) };
    lock([V(0, 0, 0), V(s * 0.34, 0.1, 0), V(s * 0.6, -0.18, 0.02), V(s * 0.66, -0.52, 0.04)], 0.19, 0.07, C.white, g, o);
    lock([V(s * 0.06, 0.07, 0.04), V(s * 0.24, 0.3, 0.04), V(s * 0.45, 0.36, 0.03)], 0.1, 0.045, C.white, g, o);
    return g;
  });

  const tails = [-1, 1].map((s) => {
    const g = bone(s > 0 ? 'tailLeft' : 'tailRight', head, s * 0.82, -0.6, -0.12);
    const c = V(-s * 1.5, -0.4, 0);
    lock([V(-s * 0.1, 0.12, 0), V(s * 0.2, -0.22, 0.06), V(s * 0.3, -0.7, 0.1), V(s * 0.52, -1.08, 0.12)], 0.24, 0.18, C.hair, g, { center: c, tip: C.tip });
    lock([V(0, 0, -0.05), V(s * 0.38, -0.3, -0.02), V(s * 0.55, -0.64, 0), V(s * 0.76, -0.7, 0.02)], 0.12, 0.1, C.hairShade, g, { center: c, tip: C.tipShade });
    bow(s < 0 ? C.pink : C.navy, g, V(s * 0.1, -0.1, 0.27));
    return g;
  });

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

  return { root, body, hips, torso, neck, head, legs, knees, feet, arms, solveArm, tails, ears, ahoge, face, updateTears, bones };
}

/* ---------- animation ---------- */
const LOOK = {
  neutral:   { eyes: 'open', mouth: 'smile', brows: 'none', blush: 0.9 },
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

export function poseTargets(s) {
    const { t, pose, emotion, gesture, gestureT } = s;
    const breathe = Math.sin(t * 2.2);
    const p = {
      y: 0, torsoY: 0.62 + breathe * 0.008, lean: 0, roll: 0, headX: 0, headY: 0, headZ: Math.sin(t * 0.7) * 0.025,
      legL: 0, legR: 0, legZ: 0, kneeL: 0.03, kneeR: 0.03, twist: 0,
      lx: -0.58, ly: 0.08 + breathe * 0.01, lz: 0.16, rx: 0.58, ry: 0.08 + breathe * 0.01, rz: 0.16,
      yaw: s.yaw, squash: 1 + breathe * 0.006, ear: 0, tail: 0,
    };
    const hands = (x, y, z) => { p.lx = -x; p.rx = x; p.ly = p.ry = y; p.lz = p.rz = z; };

    if (pose === 'walk') {
      const w = t * 9 * (s.walkSpeed || 1);
      p.legL = Math.sin(w) * 0.65; p.legR = -p.legL;
      p.kneeL = 0.06 + Math.max(0, -Math.cos(w)) * 0.7; p.kneeR = 0.06 + Math.max(0, Math.cos(w)) * 0.7;   // knees fold while a leg swings forward
      p.twist = -Math.sin(w) * 0.09;                           // pelvis follows the forward leg, chest counter-rotates
      p.y = Math.abs(Math.cos(w)) * 0.09;
      p.roll = Math.sin(w) * 0.055; p.lean = 0.09;
      p.lz = 0.1 + Math.sin(w) * 0.36; p.rz = 0.1 - Math.sin(w) * 0.36;   // arms swing against the legs
      p.ly = p.ry = 0.16;
      p.tail = Math.sin(w * 2) * 0.08; p.ear = Math.sin(w * 2) * 0.1;
    } else if (pose === 'sit' || pose === 'sleep') {
      p.y = -0.43; p.legL = p.legR = -1.5; p.legZ = 0.14; p.kneeL = p.kneeR = 0.1;
      hands(0.4, 0.04, 0.42);
      if (pose === 'sleep') {
        const b = Math.sin(t * 1.5);
        p.lean = 0.06; p.headX = 0.2 + b * 0.035; p.headZ = 0.24; p.squash = 1 + b * 0.018;
        hands(0.18, 0.05, 0.48); p.ear = -0.2;
      }
    } else if (pose === 'held') {
      p.legL = Math.sin(t * 7) * 0.3; p.legR = -p.legL;
      p.kneeL = 0.3 + Math.max(0, -Math.cos(t * 7)) * 0.3; p.kneeR = 0.3 + Math.max(0, Math.cos(t * 7)) * 0.3;
      hands(0.82, 0.5 + Math.sin(t * 8) * 0.05, 0.15);
      p.roll = s.swing || 0; p.tail = -(s.swing || 0) * 0.6;
    } else if (pose === 'fall') {
      p.legL = -0.5; p.legR = 0.3; p.kneeL = 0.5; p.kneeR = 0.2; hands(0.9, 0.95, 0.1); p.tail = 0.55; p.ear = 0.5;
    }

    if (emotion === 'cry' && pose !== 'walk' && pose !== 'held') {
      p.y = -0.36; p.legL = p.legR = -1.45; p.legZ = 0.24; p.kneeL = p.kneeR = 0.15;
      const sob = Math.sin(t * 13);
      p.lean = 0.07; p.headX = 0.08 + sob * 0.025; p.squash = 1 + sob * 0.014;
      p.lx = -0.46 - sob * 0.03; p.rx = 0.46 + sob * 0.03; p.ly = p.ry = 1.2 + sob * 0.04; p.lz = p.rz = 1.12;
      p.ear = -0.35;
    } else if (pose === 'stand') {
      if (emotion === 'happy') { p.y = Math.abs(Math.sin(t * 6)) * 0.07; hands(0.2, 0.72, 0.64); p.headZ = Math.sin(t * 3) * 0.09; }
      if (emotion === 'love') { hands(0.13, 0.74, 0.66); p.headZ = Math.sin(t * 2.4) * 0.13; p.roll = Math.sin(t * 2.4) * 0.05; }
      if (emotion === 'angry') { hands(0.68, 0.16, -0.1); p.lean = 0.08; p.headX = 0.08; p.legR = Math.max(0, Math.sin(t * 10)) * -0.4; p.kneeR = 0.03 - p.legR * 1.2; p.roll = Math.sin(t * 28) * 0.012; }
      if (emotion === 'sad') { hands(0.42, 0.02, 0.2); p.headX = 0.2; p.lean = 0.07; p.ear = -0.35; }
      if (emotion === 'surprised') { hands(0.7, 0.8, 0.4); p.lean = -0.08; p.ear = 0.4; }
      if (emotion === 'curious') { p.headZ = 0.22; p.rx = 0.3; p.ry = 0.72; p.rz = 0.78; }
      if (emotion === 'sleepy') { p.headX = 0.1 + Math.sin(t * 1.4) * 0.08; p.ear = -0.2; }
    }

    if (gesture === 'wave') { p.rx = 1.22 + Math.sin(gestureT * 11) * 0.2; p.ry = 1.05; p.rz = 0.85; p.headZ = -0.1; }
    if (gesture === 'nod') p.headX += Math.abs(Math.sin(gestureT * 7)) * 0.24;
    if (gesture === 'shake') p.headY += Math.sin(gestureT * 10) * 0.4;
    if (gesture === 'jump') { const k = Math.abs(Math.sin(gestureT * 5.5)); p.y = k * 0.38; hands(1.22, 1.12, 0.8); p.squash = 0.95 + k * 0.08; p.tail = k * 0.3; p.kneeL = p.kneeR = 0.1 + k * 0.5; }
    if (gesture === 'dance') {
      const ph = s.dancePhase !== undefined ? s.dancePhase * 1.4 : gestureT * 7;   // music: tempo follows the song
      const beat = s.beat || 0, amp = s.dancePhase !== undefined ? 0.7 + (s.energy || 0) * 0.6 : 1;
      const b = Math.sin(ph);
      p.roll = b * 0.14 * amp; p.yaw = Math.sin(ph / 2) * 0.5; p.y = Math.abs(b) * 0.14 * amp + beat * 0.1;
      p.lx = -0.85; p.rx = 0.85; p.ly = 0.55 + b * 0.5 * amp + beat * 0.25; p.ry = 0.55 - b * 0.5 * amp + beat * 0.25; p.lz = p.rz = 0.3;
      p.headZ = Math.sin(ph) * 0.1; p.tail = Math.sin(ph * 2) * 0.2; p.ear = beat * 0.25;
      if (s.dancePhase !== undefined) p.squash = 0.97 + beat * 0.05;
      p.kneeL = p.kneeR = 0.12 + Math.abs(b) * 0.22 * amp; p.twist = Math.sin(ph / 2) * 0.1;
    }
    if (gesture === 'eat') {
      const c = Math.sin(gestureT * 14);
      hands(0.11, 0.72 + c * 0.02, 0.8); p.headX = 0.06 + c * 0.03;
    }

    return p;
}

export function makeDamper() {
  const cur = {};
  const damp = (key, target, rate, dt) => {
    if (cur[key] === undefined) cur[key] = target;
    cur[key] += (target - cur[key]) * (1 - Math.exp(-rate * dt));
    return cur[key];
  };
  damp.cur = cur;
  return damp;
}

export function makeBlinker() {
  let next = 2, end = 0;
  return (t) => {
    if (t >= next) {                                   // now and then blink twice in a row
      end = t + 0.13;
      next = t + (Math.random() < 0.2 ? 0.3 : 2.5 + Math.random() * 3.5);
    }
    return t < end;
  };
}

/* Critically-ish damped spring for secondary motion. `kick` is an extra acceleration (the body's
   inertia), sub-stepped so a long frame can't blow it up. */
export function makeSprings() {
  const st = {};
  return (key, target, k, c, dt, kick = 0) => {
    const s = st[key] || (st[key] = { x: target, v: 0 });
    const n = Math.max(1, Math.ceil(dt / 0.008)), h = dt / n;
    for (let i = 0; i < n; i++) {
      s.v += (k * (target - s.x) - c * s.v + kick) * h;
      s.x += s.v * h;
    }
    return s.x;
  };
}

export { LOOK };

export function createAnimator(avatar) {
  const damp = makeDamper(), cur = damp.cur, blinking = makeBlinker(), spring = makeSprings();
  let prevY = null, prevVy = 0;

  return function update(s) {
    const { t, dt, pose, emotion, gesture } = s;
    if (!(dt > 0)) return;
    const p = poseTargets(s);
    const R = 12;
    const a = avatar;
    a.body.position.y = damp('y', p.y, 18, dt);
    a.body.rotation.y = damp('yaw', p.yaw, 8, dt);
    a.body.rotation.z = damp('roll', p.roll, R, dt);
    const sq = damp('sq', p.squash, 14, dt);
    a.body.scale.set(2 - sq, sq, 2 - sq);
    a.hips.rotation.y = damp('twist', p.twist, 10, dt);
    a.torso.position.y = p.torsoY - a.hips.position.y;
    a.torso.rotation.x = damp('lean', p.lean, R, dt);
    a.torso.rotation.y = -cur.twist * 1.4;                     // chest ends up counter-rotated against the pelvis
    const hx = damp('hx', p.headX - s.gaze.y * 0.1, R, dt), hy = damp('hy', p.headY + s.gaze.x * 0.32, R, dt), hz = damp('hz', p.headZ, 7, dt);
    a.neck.rotation.set(hx * 0.55, hy * 0.55, hz * 0.55);      // the turn is shared by neck and head, so it curves instead of hinging
    a.head.rotation.set(hx * 0.45, hy * 0.45, hz * 0.45);
    const legL = damp('legL', p.legL, 20, dt), legR = damp('legR', p.legR, 20, dt);
    const kneeL = damp('kneeL', p.kneeL, 20, dt), kneeR = damp('kneeR', p.kneeR, 20, dt);
    a.legs[0].rotation.x = legL;
    a.legs[1].rotation.x = legR;
    a.legs[0].rotation.y = -damp('legZ', p.legZ, R, dt);
    a.legs[1].rotation.y = cur.legZ;
    a.knees[0].rotation.x = kneeL; a.knees[1].rotation.x = kneeR;
    a.feet[0].rotation.x = -(legL + kneeL) * 0.4;              // shoes stay closer to flat than the shin
    a.feet[1].rotation.x = -(legR + kneeR) * 0.4;
    for (const [i, k] of [[0, 'l'], [1, 'r']]) {
      a.solveArm(a.arms[i], V(damp(k + 'x', p[k + 'x'], R, dt), damp(k + 'y', p[k + 'y'], R, dt), damp(k + 'z', p[k + 'z'], R, dt)));
    }

    // secondary motion: ears, tails and ahoge lag behind the body's vertical acceleration
    const vy = prevY === null ? 0 : (cur.y - prevY) / dt;
    const acc = prevY === null ? 0 : Math.max(-80, Math.min(80, (vy - prevVy) / dt));
    prevY = cur.y; prevVy = vy;
    const tail = damp('tail', p.tail, 7, dt);
    const ear = damp('ear', p.ear, 7, dt);
    for (const [i, sign] of [[0, -1], [1, 1]]) {
      const tl = spring('tail' + i, tail + Math.sin(t * 1.8 + i) * 0.03, 70, 9, dt, -acc * 1.2);
      const er = spring('ear' + i, ear + Math.sin(t * 2.1) * 0.04, 90, 11, dt, -acc * 0.8);
      a.tails[i].rotation.z = sign * Math.max(-0.7, Math.min(0.7, tl));
      a.tails[i].rotation.x = Math.sin(t * 1.4 + i * 2) * 0.03;
      a.ears[i].rotation.z = sign * Math.max(-0.7, Math.min(0.7, er));
    }
    a.ahoge.rotation.z = spring('ahoge', Math.sin(t * 2.6) * 0.1 + tail * 0.5, 45, 4, dt, -acc * 1.5);

    let look = LOOK[emotion] || LOOK.neutral;
    if (emotion === 'neutral' && !gesture && pose !== 'walk' && t % 8 < 5) look = { ...look, eyes: 'happy' };   // idle: mostly the happy ^ ^ eyes, like the reference
    a.face.draw({
      ...look, blink: blinking(t), gx: damp('fgx', s.gaze.x, 14, dt), gy: -damp('fgy', s.gaze.y, 14, dt),
      talk: gesture === 'eat' ? (Math.floor(t * 8) % 2 ? 2 : 1) : s.talking ? Math.floor(t * 9) % 3 : 0,
    });
    a.updateTears(t, emotion === 'cry');
  };
}
