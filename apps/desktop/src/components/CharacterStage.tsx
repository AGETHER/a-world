import { useEffect, useRef, useState } from "react";
import * as THREE from "three";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";

import { buildCharacter, disposeCharacter } from "../lib/characterModel";
import { NO_ASSETS, disposePartAssets, loadPartAssets, type PartAssets } from "../lib/partAssets";
import { clampDelta, poseFrame, type PoseId } from "../lib/poses";
import { applyPose } from "../lib/rig";
import type { Look } from "../lib/workshop";

/** The shortest time between two animation frames (CHW-6). */
const FRAME_MS = 1000 / 30 - 2;

interface Scene {
  renderer: THREE.WebGLRenderer;
  scene: THREE.Scene;
  camera: THREE.PerspectiveCamera;
  controls: OrbitControls;
  model: THREE.Group | null;
  render: () => void;
}

const TARGET = new THREE.Vector3(0, 1.5, 0);
const HOME = new THREE.Vector3(3.1, 2.9, 6.9);

function webglAvailable(): boolean {
  try {
    const canvas = document.createElement("canvas");
    return Boolean(canvas.getContext("webgl2") ?? canvas.getContext("webgl"));
  } catch {
    return false;
  }
}

/**
 * Interactive 3D preview of the character: drag to rotate, wheel or pinch to zoom.
 * The scene is created once; a new look swaps only the character model. The idle animation
 * (CHW-6) runs while the page is visible and the canvas is on screen; with reduced motion
 * the character stands still in a single frame.
 */
export function CharacterStage({ look, pose = "neutral" }: { look: Look; pose?: PoseId }) {
  const host = useRef<HTMLDivElement>(null);
  const stage = useRef<Scene | null>(null);
  // Draws the current frame of the pose; set by the animation effect below.
  const paint = useRef<(() => void) | null>(null);
  // The time of the animation, kept across the changes of the pose.
  const clock = useRef(0);
  const [failed] = useState(() => !webglAvailable());
  // Authored part models load once; until then (or if they fail) the primitives are shown.
  const [assets, setAssets] = useState<PartAssets>(NO_ASSETS);
  useEffect(() => {
    if (failed) return;
    let live = true;
    let owned: PartAssets = NO_ASSETS;
    void loadPartAssets().then((loaded) => {
      if (live) {
        owned = loaded;
        setAssets(loaded);
      } else disposePartAssets(loaded);
    });
    return () => {
      live = false;
      disposePartAssets(owned);
    };
  }, [failed]);

  useEffect(() => {
    const el = host.current;
    if (!el || failed) return;

    const renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true });
    renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
    renderer.shadowMap.enabled = true;
    // PCFSoftShadowMap was removed in three r186; PCFShadowMap is the supported default.
    renderer.shadowMap.type = THREE.PCFShadowMap;
    renderer.outputColorSpace = THREE.SRGBColorSpace;
    renderer.domElement.dataset.testid = "character-canvas";
    el.appendChild(renderer.domElement);

    const scene = new THREE.Scene();
    const camera = new THREE.PerspectiveCamera(35, 1, 0.1, 100);
    camera.position.copy(HOME);

    // Warm key light, cool soft fill and a sky/ground bounce: friendly, never harsh.
    scene.add(new THREE.HemisphereLight("#fff8e7", "#cdebd9", 1.4));
    const key = new THREE.DirectionalLight("#fff1d6", 2.2);
    key.position.set(3, 6, 4);
    key.castShadow = true;
    key.shadow.mapSize.set(1024, 1024);
    key.shadow.camera.left = -3;
    key.shadow.camera.right = 3;
    key.shadow.camera.top = 4;
    key.shadow.camera.bottom = -1;
    scene.add(key);
    const rim = new THREE.DirectionalLight("#bfe3ff", 0.9);
    rim.position.set(-4, 3, -4);
    scene.add(rim);

    // Round pastel podium the character stands on.
    const podium = new THREE.Mesh(
      new THREE.CylinderGeometry(1.5, 1.6, 0.2, 48),
      new THREE.MeshStandardMaterial({ color: "#bfe8d6", roughness: 0.9 }),
    );
    podium.position.y = -0.1;
    podium.receiveShadow = true;
    scene.add(podium);

    const controls = new OrbitControls(camera, renderer.domElement);
    controls.target.copy(TARGET);
    controls.enableDamping = true;
    controls.enablePan = false;
    controls.minDistance = 3.2;
    controls.maxDistance = 10;
    controls.minPolarAngle = 0.25;
    controls.maxPolarAngle = Math.PI / 2 - 0.05;
    controls.update();

    const render = () => renderer.render(scene, camera);
    const resize = () => {
      const w = el.clientWidth || 1;
      const h = el.clientHeight || 1;
      renderer.setSize(w, h, false);
      camera.aspect = w / h;
      camera.updateProjectionMatrix();
      render();
    };
    resize();
    const observer = new ResizeObserver(resize);
    observer.observe(el);

    // Render on demand: damping needs frames only while the user moves the camera.
    let frame = 0;
    const tick = () => {
      if (controls.update()) {
        render();
        frame = requestAnimationFrame(tick);
      } else {
        frame = 0;
      }
    };
    const onChange = () => {
      render();
      if (!frame) frame = requestAnimationFrame(tick);
    };
    controls.addEventListener("change", onChange);

    stage.current = { renderer, scene, camera, controls, model: null, render };

    return () => {
      cancelAnimationFrame(frame);
      observer.disconnect();
      controls.removeEventListener("change", onChange);
      controls.dispose();
      if (stage.current?.model) disposeCharacter(stage.current.model);
      podium.geometry.dispose();
      (podium.material as THREE.Material).dispose();
      renderer.dispose();
      renderer.domElement.remove();
      stage.current = null;
    };
  }, [failed]);

  // The idle animation (CHW-6). The loop runs only while the page is visible, the canvas is
  // on screen and the motion is not reduced; otherwise a single frame is drawn.
  useEffect(() => {
    const s = stage.current;
    if (!s) return;
    const motion =
      typeof window.matchMedia === "function"
        ? window.matchMedia("(prefers-reduced-motion: reduce)")
        : null;
    let reduced = motion?.matches ?? false;
    let onScreen = true;
    let previous = 0;
    let frame = 0;

    const draw = () => {
      const model = s.model;
      if (!model) return;
      applyPose(model, poseFrame(pose, clock.current, reduced ? "reduced" : "full"));
      s.render();
    };
    paint.current = draw;

    // The idle motion is slow, so ~30 frames a second look smooth and halve the GPU work.
    const loop = (now: number) => {
      frame = requestAnimationFrame(loop);
      if (now - previous < FRAME_MS) return;
      clock.current += clampDelta((now - previous) / 1000);
      previous = now;
      draw();
    };

    const running = () => !reduced && onScreen && document.visibilityState === "visible";

    const sync = () => {
      if (frame) {
        cancelAnimationFrame(frame);
        frame = 0;
      }
      if (running()) {
        previous = performance.now();
        frame = requestAnimationFrame(loop);
      } else {
        draw();
      }
    };

    const onMotion = () => {
      reduced = motion?.matches ?? false;
      sync();
    };
    const onVisibility = () => sync();
    motion?.addEventListener("change", onMotion);
    document.addEventListener("visibilitychange", onVisibility);

    // The loop pauses while the canvas is scrolled out of view.
    const observer =
      typeof IntersectionObserver === "undefined"
        ? null
        : new IntersectionObserver((entries) => {
            onScreen = entries.some((entry) => entry.isIntersecting);
            sync();
          });
    if (observer && host.current) observer.observe(host.current);

    sync();

    return () => {
      if (frame) cancelAnimationFrame(frame);
      frame = 0;
      observer?.disconnect();
      motion?.removeEventListener("change", onMotion);
      document.removeEventListener("visibilitychange", onVisibility);
      paint.current = null;
    };
  }, [pose]);

  useEffect(() => {
    const s = stage.current;
    if (!s) return;
    if (s.model) {
      s.scene.remove(s.model);
      disposeCharacter(s.model);
    }
    s.model = buildCharacter(look, assets);
    s.scene.add(s.model);
    // The new model is posed right away, so it never shows the rest pose for a frame.
    paint.current?.();
  }, [look, assets]);

  function turn(by: number) {
    const s = stage.current;
    if (!s) return;
    const offset = s.camera.position.clone().sub(TARGET);
    offset.applyAxisAngle(new THREE.Vector3(0, 1, 0), by);
    s.camera.position.copy(TARGET).add(offset);
    s.controls.update();
    s.render();
  }

  function zoom(factor: number) {
    const s = stage.current;
    if (!s) return;
    const offset = s.camera.position.clone().sub(TARGET);
    const len = THREE.MathUtils.clamp(
      offset.length() * factor,
      s.controls.minDistance,
      s.controls.maxDistance,
    );
    s.camera.position.copy(TARGET).add(offset.setLength(len));
    s.controls.update();
    s.render();
  }

  function recenter() {
    const s = stage.current;
    if (!s) return;
    s.camera.position.copy(HOME);
    s.controls.target.copy(TARGET);
    s.controls.update();
    s.render();
  }

  const tool =
    "grid h-10 w-10 place-items-center rounded-full bg-white/90 text-lg text-ink shadow-sm ring-1 ring-black/5 transition hover:-translate-y-0.5 hover:bg-white";

  return (
    <div className="relative flex-1 min-h-[26rem] w-full overflow-hidden rounded-[2rem] bg-[radial-gradient(circle_at_50%_35%,#fffdf6_0%,#fdf1d8_55%,#f7e2c4_100%)]">
      <div
        ref={host}
        className="absolute inset-0 cursor-grab active:cursor-grabbing [&>canvas]:block [&>canvas]:h-full [&>canvas]:w-full"
        role="img"
        aria-label="3D preview of your character. Drag to rotate, scroll to zoom."
      />
      {failed && (
        <p
          role="alert"
          className="absolute inset-0 grid place-items-center p-8 text-center text-muted"
        >
          3D preview needs WebGL, which this device does not offer.
        </p>
      )}
      <div
        role="group"
        className="absolute bottom-4 left-1/2 flex -translate-x-1/2 gap-2"
        aria-label="View"
      >
        <button
          type="button"
          className={tool}
          onClick={() => turn(-Math.PI / 6)}
          aria-label="Rotate left"
        >
          ⟲
        </button>
        <button type="button" className={tool} onClick={() => zoom(0.85)} aria-label="Zoom in">
          +
        </button>
        <button type="button" className={tool} onClick={recenter} aria-label="Recenter view">
          ◎
        </button>
        <button type="button" className={tool} onClick={() => zoom(1.18)} aria-label="Zoom out">
          −
        </button>
        <button
          type="button"
          className={tool}
          onClick={() => turn(Math.PI / 6)}
          aria-label="Rotate right"
        >
          ⟳
        </button>
      </div>
    </div>
  );
}
