import * as THREE from 'three';
import { FRAME } from './adapters/util.js';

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

  let avatar = null, size = [0, 0], helper = null, showBones = false;
  const syncHelper = () => {
    if (helper) { scene.remove(helper); helper.dispose(); helper = null; }
    if (showBones && avatar?.skeletonRoot) {
      helper = new THREE.SkeletonHelper(avatar.skeletonRoot);
      helper.renderOrder = 999;
      scene.add(helper);
    }
  };
  const stage = {
    get avatar() { return avatar; },
    shadow,
    setAvatar(next) {
      const old = avatar;
      avatar = next;
      scene.add(next.root);
      if (old) { scene.remove(old.root); old.dispose(); }
      syncHelper();
    },
    /** Draw the bone hierarchy over the avatar (debug). Works for Mimi and for VRM models. */
    showSkeleton(on = !showBones) { showBones = !!on; syncHelper(); return showBones; },
    update(state) { avatar?.update(state); },
    resize(w, h) {
      size = [w, h];
      renderer.setSize(w, h, false);
      canvas.style.width = w + 'px'; canvas.style.height = h + 'px';
      camera.aspect = w / h;
      const dist = (FRAME.frameHeight / 2) / Math.tan(THREE.MathUtils.degToRad(9));
      camera.position.set(0, FRAME.lookY + dist * 0.07, dist);
      camera.lookAt(0, FRAME.lookY, 0);
      camera.updateProjectionMatrix();
    },
    render() { renderer.render(scene, camera); },
    stats: () => ({ ...renderer.info.memory, calls: renderer.info.render.calls }),
    snapshot() { renderer.render(scene, camera); return canvas.toDataURL('image/png'); },
  };
  return stage;
}
