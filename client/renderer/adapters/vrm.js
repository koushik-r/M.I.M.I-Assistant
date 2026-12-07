import * as THREE from 'three';
import { GLTFLoader } from 'three/examples/jsm/loaders/GLTFLoader.js';
import { VRMLoaderPlugin, VRMUtils } from '@pixiv/three-vrm';
import { poseTargets, makeDamper, makeBlinker } from '../avatar.js';
import { disposeTree, FRAME } from './util.js';

const V = (x, y, z) => new THREE.Vector3(x, y, z);

export const EMOTION_MAP = {
  neutral: {}, happy: { happy: 0.85 }, love: { happy: 0.6, relaxed: 0.5 }, sad: { sad: 0.9 }, cry: { sad: 1 },
  angry: { angry: 0.9 }, surprised: { surprised: 1 }, curious: { surprised: 0.3 }, sleepy: { relaxed: 0.5, blink: 0.55 },
  asleep: { blink: 1, relaxed: 0.3 },
};
const PRESETS = ['happy', 'angry', 'sad', 'relaxed', 'surprised'];
const VISEMES = ['aa', 'ih', 'ou'];

function metaOf(vrm) {
  const m = vrm.meta || {};
  const list = (v) => (Array.isArray(v) ? v.join(', ') : v || '');
  return {
    name: m.name || m.title || '', author: list(m.authors || m.author), license: m.licenseName || m.licenseUrl || m.otherLicenseUrl || '',
    version: vrm.meta?.metaVersion === '1' ? '1.0' : '0.x',
  };
}

export async function createVrmAdapter(source, options = {}) {
  const loader = new GLTFLoader();
  loader.register((parser) => new VRMLoaderPlugin(parser));
  const gltf = await new Promise((resolve, reject) => loader.parse(source, '', resolve, reject));
  const vrm = gltf.userData.vrm;
  if (!vrm) { disposeTree(gltf.scene); throw new Error('This file is not a VRM model'); }
  VRMUtils.removeUnnecessaryVertices(gltf.scene);
  VRMUtils.combineSkeletons(gltf.scene);
  VRMUtils.rotateVRM0(vrm);                       // VRM 0.x faces -Z; this turns it to face the camera like 1.0
  vrm.scene.traverse((o) => { o.frustumCulled = false; });   // skinned bounds are unreliable once posed

  const holder = new THREE.Group();               // yaw / roll / squash / bounce
  const root = new THREE.Group();                 // feet position
  holder.add(vrm.scene);
  root.add(holder);
  vrm.scene.updateMatrixWorld(true);
  const box = new THREE.Box3().setFromObject(vrm.scene);
  const h = Math.max(0.01, box.max.y - box.min.y);
  const k = (FRAME.height / h) * (options.scale > 0 ? options.scale : 1);
  vrm.scene.scale.setScalar(k);
  vrm.scene.position.set(-((box.min.x + box.max.x) / 2) * k, -box.min.y * k + (options.offsetY || 0), -((box.min.z + box.max.z) / 2) * k);

  const bone = (name) => vrm.humanoid.getNormalizedBoneNode(name);
  const B = Object.fromEntries(['spine', 'neck', 'head', 'leftUpperArm', 'rightUpperArm', 'leftLowerArm', 'rightLowerArm',
    'leftUpperLeg', 'rightUpperLeg', 'leftLowerLeg', 'rightLowerLeg'].map((n) => [n, bone(n)]));
  if (vrm.lookAt) { vrm.lookAt.autoUpdate = false; vrm.lookAt.target = null; }

  const emap = { ...EMOTION_MAP, ...(options.emotionMap || {}) };
  const damp = makeDamper(), blinking = makeBlinker();
  const x = vrm.expressionManager;
  const has = (n) => !!x?.getExpression(n);
  const rest = V(1, 0, 0);                        // T-pose arms point along +X (left) / -X (right) in normalized space
  const q = new THREE.Quaternion();

  const arm = (node, lower, side, hx, hy, hz, dt, key) => {
    if (!node) return;
    const dir = V(side * (hx - 0.4), (hy - 0.35) * 2, hz).normalize();
    q.setFromUnitVectors(V(side, 0, 0), dir);
    const e = new THREE.Euler().setFromQuaternion(q, 'XYZ');
    node.rotation.set(damp(key + 'ax', e.x, 12, dt), damp(key + 'ay', e.y, 12, dt), damp(key + 'az', e.z, 12, dt));
    if (lower) lower.rotation.y = damp(key + 'el', side * -Math.max(0, hz) * 0.9, 12, dt);   // elbows bend as hands come forward
  };

  const tears = [];
  const eyeL = bone('leftEye'), eyeR = bone('rightEye'), headNode = B.head;
  if (eyeL && eyeR && headNode) {
    vrm.scene.updateMatrixWorld(true);
    const wl = eyeL.getWorldPosition(V(0, 0, 0)), wr = eyeR.getWorldPosition(V(0, 0, 0));
    const span = wl.distanceTo(wr) / k;                       // eye distance in the model's own units
    const mat = new THREE.MeshBasicMaterial({ color: 0x74c4f4, transparent: true, opacity: 0.9 });
    const geo = new THREE.SphereGeometry(span * 0.06, 10, 8);
    for (let i = 0; i < 12; i++) {
      const m = new THREE.Mesh(geo, mat);
      m.scale.set(1, 1.5, 0.7); m.visible = false;
      headNode.add(m);
      tears.push({ m, side: i % 2 ? 1 : -1, phase: Math.floor(i / 2) / 6, eye: headNode.worldToLocal((i % 2 ? wl : wr).clone()), span });
    }
  }
  const tearsStep = (t, on) => {
    for (const d of tears) {
      d.m.visible = on;
      if (!on) continue;
      const f = (t * 1.3 + d.phase) % 1;
      d.m.position.set(d.eye.x + d.side * d.span * 0.08 * f, d.eye.y - d.span * 0.15 + (f * 0.3 - f * f * 0.9) * d.span, d.eye.z + d.span * 0.2);
    }
  };
  let lastPose = 'stand';

  const adapter = {
    kind: 'vrm', name: metaOf(vrm).name || 'Companion', meta: metaOf(vrm),
    root, vrm, skeletonRoot: vrm.scene,
    bounds: { hitW: FRAME.hitW, hitH: FRAME.height },
    update(s) {
      const { t, dt, emotion, gesture } = s;
      const p = poseTargets(s);
      const R = 12;
      holder.position.y = damp('y', p.y, 18, dt);
      holder.rotation.y = damp('yaw', p.yaw, 8, dt);
      holder.rotation.z = damp('roll', p.roll, R, dt);
      const sq = damp('sq', p.squash, 14, dt);
      holder.scale.set(2 - sq, sq, 2 - sq);

      if (B.spine) B.spine.rotation.x = damp('lean', p.lean, R, dt);
      const hx = damp('hx', p.headX - s.gaze.y * 0.1, R, dt), hy = damp('hy', p.headY + s.gaze.x * 0.32, R, dt), hz = damp('hz', p.headZ, 7, dt);
      if (B.neck) B.neck.rotation.set(hx * 0.4, hy * 0.4, hz * 0.4);
      if (B.head) B.head.rotation.set(hx * 0.6, hy * 0.6, hz * 0.6);

      const legL = damp('legL', p.legL, 20, dt), legR = damp('legR', p.legR, 20, dt), splay = damp('legZ', p.legZ, R, dt);
      const knee = (a) => (a < -0.9 ? -a * 0.93 : Math.max(0, a) * 0.8);
      if (B.leftUpperLeg) B.leftUpperLeg.rotation.set(legL, 0, splay);
      if (B.rightUpperLeg) B.rightUpperLeg.rotation.set(legR, 0, -splay);
      if (B.leftLowerLeg) B.leftLowerLeg.rotation.x = knee(legL);
      if (B.rightLowerLeg) B.rightLowerLeg.rotation.x = knee(legR);

      arm(B.leftUpperArm, B.leftLowerArm, 1, -damp('lx', p.lx, R, dt), damp('ly', p.ly, R, dt), damp('lz', p.lz, R, dt), dt, 'L');
      arm(B.rightUpperArm, B.rightLowerArm, -1, damp('rx', p.rx, R, dt), damp('ry', p.ry, R, dt), damp('rz', p.rz, R, dt), dt, 'R');

      if (x) {
        const want = emap[emotion] || emap.neutral;
        for (const n of PRESETS) if (has(n)) x.setValue(n, damp('x_' + n, want[n] || 0, 10, dt));
        const blink = damp('x_blinkpulse', blinking(t) ? 1 : 0, 45, dt);   // eyelids close and open instead of snapping
        if (has('blink')) x.setValue('blink', Math.max(damp('x_blink', want.blink || 0, 10, dt), blink));
        const talk = gesture === 'eat' ? (Math.floor(t * 8) % 2 ? 'oh' : null) : s.talking ? VISEMES[Math.floor(t * 9) % 3] : null;
        for (const n of [...VISEMES, 'oh']) if (has(n)) x.setValue(n, damp('x_' + n, n === talk ? 0.6 : 0, 25, dt));
      }
      tearsStep(t, emotion === 'cry' && s.pose !== 'walk' && s.pose !== 'held');
      if (['held', 'fall'].includes(lastPose) && !['held', 'fall'].includes(s.pose)) vrm.springBoneManager?.reset();   // settle hair/cloth after a drop
      lastPose = s.pose;
      if (vrm.lookAt) { vrm.lookAt.yaw = s.gaze.x * 25; vrm.lookAt.pitch = s.gaze.y * 15; }
      vrm.update(dt);
    },
    dispose() { VRMUtils.deepDispose(vrm.scene); disposeTree(root); },
  };
  return adapter;
}
