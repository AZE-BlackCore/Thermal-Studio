(() => {
  const $ = (id) => document.getElementById(id);
  const canvas = $('stepCanvas');
  const pane = $('stepPane');
  const loading = $('stepLoading');
  const loadingText = $('stepLoadingText');
  const hud = $('stepHud');
  if (!canvas || !pane || !loading || !hud) return;

  let gl = null;
  let programs = null;
  let scene = null;
  let currentPath = '';
  let currentSignature = '';
  let loadToken = 0;
  let raf = 0;
  let running = false;
  let visible = false;
  let resizeObserver = null;

  const cam = {
    yaw: -0.58,
    pitch: 0.52,
    dist: 160,
    target: [0, 0, 0],
    fov: 32,
  };

  function setStatus(text) {
    hud.textContent = text;
  }

  function showLoading(text) {
    loadingText.textContent = text;
    loading.hidden = false;
  }

  function hideLoading() {
    loading.hidden = true;
  }

  function fail(message) {
    hideLoading();
    setStatus(`STEP 3D · ${message}`);
    console.error('[step-view]', message);
  }

  function shader(type, source) {
    const shaderObject = gl.createShader(type);
    gl.shaderSource(shaderObject, source);
    gl.compileShader(shaderObject);
    if (!gl.getShaderParameter(shaderObject, gl.COMPILE_STATUS)) {
      throw new Error(gl.getShaderInfoLog(shaderObject) || 'shader compile failed');
    }
    return shaderObject;
  }

  function program(vertexSource, fragmentSource) {
    const result = gl.createProgram();
    gl.attachShader(result, shader(gl.VERTEX_SHADER, vertexSource));
    gl.attachShader(result, shader(gl.FRAGMENT_SHADER, fragmentSource));
    gl.linkProgram(result);
    if (!gl.getProgramParameter(result, gl.LINK_STATUS)) {
      throw new Error(gl.getProgramInfoLog(result) || 'program link failed');
    }
    return result;
  }

  const VS_SURF = `#version 300 es
layout(location=0) in vec3 aPos;
layout(location=1) in vec3 aColor;
uniform mat4 uVP;
out vec3 vP;
out vec3 vC;
void main(){
  vP = aPos;
  vC = aColor;
  gl_Position = uVP * vec4(aPos, 1.0);
}`;

  const FS_SURF = `#version 300 es
precision highp float;
in vec3 vP;
in vec3 vC;
uniform vec3 uEye;
uniform vec3 uTint;
uniform float uTintOn;
out vec4 frag;
vec3 toLin(vec3 c){ return pow(c, vec3(2.2)); }
vec3 toSrgb(vec3 c){ return pow(max(c, 0.0), vec3(1.0 / 2.2)); }
void main(){
  vec3 N = normalize(cross(dFdx(vP), dFdy(vP)));
  if (!gl_FrontFacing) N = -N;
  vec3 V = normalize(uEye - vP);
  vec3 L1 = normalize(vec3(-0.42, 0.82, 0.52));
  vec3 L2 = normalize(vec3(0.66, 0.34, -0.42));
  float d1 = max(dot(N, L1), 0.0);
  float d2 = max(dot(N, L2), 0.0);
  float spec = pow(max(dot(N, normalize(L1 + V)), 0.0), 48.0);
  float rim = pow(1.0 - max(dot(N, V), 0.0), 3.0);
  vec3 base = toLin(vC);
  if (uTintOn > 0.5) base = mix(base, toLin(uTint), 0.55);
  float sh = 0.34 + 0.46 * d1 + 0.18 * d2;
  float k = smoothstep(0.02, 0.22, max(base.r, max(base.g, base.b)));
  vec3 color = base * sh + vec3(0.22 * spec * k) + vec3(0.05 * rim * k);
  frag = vec4(toSrgb(color), 1.0);
}`;

  function initGl() {
    if (gl) return;
    gl = canvas.getContext('webgl2', { antialias: true, alpha: false, powerPreference: 'high-performance' });
    if (!gl) throw new Error('当前 WebView 不支持 WebGL2');
    const surface = program(VS_SURF, FS_SURF);
    programs = {
      surf: surface,
      surfUniforms: {
        uVP: gl.getUniformLocation(surface, 'uVP'),
        uEye: gl.getUniformLocation(surface, 'uEye'),
        uTint: gl.getUniformLocation(surface, 'uTint'),
        uTintOn: gl.getUniformLocation(surface, 'uTintOn'),
      },
    };
  }

  function clamp(value, min, max) {
    return Math.min(max, Math.max(min, value));
  }

  function perspective(fovy, aspect, near, far) {
    const f = 1 / Math.tan(fovy / 2);
    const nf = 1 / (near - far);
    return new Float32Array([
      f / aspect, 0, 0, 0,
      0, f, 0, 0,
      0, 0, (far + near) * nf, -1,
      0, 0, 2 * far * near * nf, 0,
    ]);
  }

  function lookAt(eye, target, up) {
    let zx = eye[0] - target[0];
    let zy = eye[1] - target[1];
    let zz = eye[2] - target[2];
    let length = Math.hypot(zx, zy, zz) || 1;
    zx /= length;
    zy /= length;
    zz /= length;
    let xx = up[1] * zz - up[2] * zy;
    let xy = up[2] * zx - up[0] * zz;
    let xz = up[0] * zy - up[1] * zx;
    length = Math.hypot(xx, xy, xz) || 1;
    xx /= length;
    xy /= length;
    xz /= length;
    const yx = zy * xz - zz * xy;
    const yy = zz * xx - zx * xz;
    const yz = zx * xy - zy * xx;
    return new Float32Array([
      xx, yx, zx, 0,
      xy, yy, zy, 0,
      xz, yz, zz, 0,
      -(xx * eye[0] + xy * eye[1] + xz * eye[2]),
      -(yx * eye[0] + yy * eye[1] + yz * eye[2]),
      -(zx * eye[0] + zy * eye[1] + zz * eye[2]),
      1,
    ]);
  }

  function multiply(a, b) {
    const out = new Float32Array(16);
    for (let column = 0; column < 4; column += 1) {
      for (let row = 0; row < 4; row += 1) {
        out[column * 4 + row] =
          a[row] * b[column * 4] +
          a[4 + row] * b[column * 4 + 1] +
          a[8 + row] * b[column * 4 + 2] +
          a[12 + row] * b[column * 4 + 3];
      }
    }
    return out;
  }

  function eyePosition() {
    const cosPitch = Math.cos(cam.pitch);
    const sinPitch = Math.sin(cam.pitch);
    return [
      cam.target[0] + cam.dist * cosPitch * Math.sin(cam.yaw),
      cam.target[1] + cam.dist * sinPitch,
      cam.target[2] + cam.dist * cosPitch * Math.cos(cam.yaw),
    ];
  }

  function viewProjection() {
    const eye = eyePosition();
    const projection = perspective((cam.fov * Math.PI) / 180, canvas.width / canvas.height, 0.5, 2000);
    return { vp: multiply(projection, lookAt(eye, cam.target, [0, 1, 0])), eye };
  }

  function uploadMesh(mesh) {
    const vao = gl.createVertexArray();
    gl.bindVertexArray(vao);
    const positionBuffer = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, positionBuffer);
    gl.bufferData(gl.ARRAY_BUFFER, mesh.positions, gl.STATIC_DRAW);
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 0, 0);
    const colorBuffer = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, colorBuffer);
    gl.bufferData(gl.ARRAY_BUFFER, mesh.colors, gl.STATIC_DRAW);
    gl.enableVertexAttribArray(1);
    gl.vertexAttribPointer(1, 3, gl.FLOAT, false, 0, 0);
    const indexBuffer = gl.createBuffer();
    gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, indexBuffer);
    gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, mesh.indices, gl.STATIC_DRAW);
    gl.bindVertexArray(null);
    return { vao, count: mesh.indices.length, indexed: true, buffers: [positionBuffer, colorBuffer, indexBuffer] };
  }

  function deleteSceneObjects() {
    if (!scene || !gl) return;
    for (const object of [scene.board, ...scene.parts]) {
      for (const mesh of object.meshes) {
        if (mesh.gl) {
          gl.deleteVertexArray(mesh.gl.vao);
          for (const buffer of mesh.gl.buffers || []) gl.deleteBuffer(buffer);
          mesh.gl = null;
        }
      }
    }
  }

  function uploadScene(data) {
    deleteSceneObjects();
    data.board.meshes = [{ ...data.board, gl: uploadMesh(data.board) }];
    for (const part of data.parts) {
      part.meshes = part.meshes.map((mesh) => ({ ...mesh, gl: uploadMesh(mesh) }));
    }
    scene = data;
    cam.target = [
      (data.boardBox[0] + data.boardBox[3]) / 2,
      Math.max(1.5, (data.boardBox[1] + data.boardBox[4]) / 2),
      (data.boardBox[2] + data.boardBox[5]) / 2,
    ];
    fitCamera();
    const refs = data.referenceCount > 0 ? ` / ${data.referenceCount} 位号` : '';
    const field = data.field ? ` · ${data.field.min_c.toFixed(1)}–${data.field.max_c.toFixed(1)}℃` : '';
    setStatus(`${data.source} · ${data.meshCount} 实体${refs} · ${data.triangleCount.toLocaleString()} 三角形${field}`);
  }

  function fitCamera() {
    if (!scene) return;
    const board = scene.boardBox;
    const width = board[3] - board[0];
    const depth = board[5] - board[2];
    const height = board[4] - board[1];
    cam.target = [
      (board[0] + board[3]) / 2,
      Math.max(1.5, (board[1] + board[4]) / 2),
      (board[2] + board[5]) / 2,
    ];
    cam.dist = Math.max(width, depth, height * 2.2) * 1.65;
  }

  function setView(kind) {
    if (!scene) return;
    if (kind === 'iso') {
      cam.yaw = -0.58;
      cam.pitch = 0.52;
      fitCamera();
    } else if (kind === 'top') {
      cam.yaw = 0;
      cam.pitch = 1.50;
      fitCamera();
    } else if (kind === 'bottom') {
      cam.yaw = 0;
      cam.pitch = -1.50;
      fitCamera();
    } else if (kind === 'front') {
      cam.yaw = 0;
      cam.pitch = 0;
      fitCamera();
    } else if (kind === 'side') {
      cam.yaw = Math.PI / 2;
      cam.pitch = 0;
      fitCamera();
    } else {
      fitCamera();
    }
    markViewButton(kind);
    renderNow();
  }

  function markViewButton(kind) {
    for (const button of pane.querySelectorAll('[data-step-view]')) {
      button.classList.toggle('on', button.dataset.stepView === kind);
    }
  }

  function resize() {
    if (!gl || !visible) return;
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    const width = Math.max(1, Math.floor(canvas.clientWidth * dpr));
    const height = Math.max(1, Math.floor(canvas.clientHeight * dpr));
    if (canvas.width !== width || canvas.height !== height) {
      canvas.width = width;
      canvas.height = height;
    }
  }

  function renderNow() {
    if (!gl || !scene) return;
    resize();
    const { vp, eye } = viewProjection();
    gl.viewport(0, 0, canvas.width, canvas.height);
    gl.clearColor(0.027, 0.043, 0.063, 1);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    gl.enable(gl.DEPTH_TEST);
    gl.disable(gl.CULL_FACE);
    gl.useProgram(programs.surf);
    const uniforms = programs.surfUniforms;
    gl.uniformMatrix4fv(uniforms.uVP, false, vp);
    gl.uniform3fv(uniforms.uEye, eye);
    gl.uniform1f(uniforms.uTintOn, 0.0);
    for (const object of [scene.board, ...scene.parts]) {
      for (const mesh of object.meshes) {
        if (!mesh.gl) continue;
        gl.bindVertexArray(mesh.gl.vao);
        gl.drawElements(gl.TRIANGLES, mesh.gl.count, gl.UNSIGNED_INT, 0);
      }
    }
  }

  function loop() {
    if (!running) return;
    renderNow();
    raf = requestAnimationFrame(loop);
  }

  function start() {
    if (!visible) return;
    running = true;
    if (!raf) raf = requestAnimationFrame(loop);
  }

  function stop() {
    running = false;
    if (raf) {
      cancelAnimationFrame(raf);
      raf = 0;
    }
  }

  function show() {
    visible = true;
    try {
      initGl();
      if (!resizeObserver) {
        resizeObserver = new ResizeObserver(() => {
          if (visible) {
            resize();
            renderNow();
          }
        });
        resizeObserver.observe(canvas);
      }
      requestAnimationFrame(() => {
        resize();
        renderNow();
        start();
      });
    } catch (error) {
      fail(error?.message || String(error));
    }
  }

  function hide() {
    visible = false;
    stop();
  }

  function clear() {
    loadToken += 1;
    deleteSceneObjects();
    scene = null;
    currentPath = '';
    currentSignature = '';
    hideLoading();
    setStatus('STEP 3D · 等待加载');
  }

  function bboxOf(positions) {
    const box = [Infinity, Infinity, Infinity, -Infinity, -Infinity, -Infinity];
    for (let index = 0; index < positions.length; index += 3) {
      for (let axis = 0; axis < 3; axis += 1) {
        box[axis] = Math.min(box[axis], positions[index + axis]);
        box[axis + 3] = Math.max(box[axis + 3], positions[index + axis]);
      }
    }
    return box;
  }

  function unionBox(a, b) {
    return [
      Math.min(a[0], b[0]), Math.min(a[1], b[1]), Math.min(a[2], b[2]),
      Math.max(a[3], b[3]), Math.max(a[4], b[4]), Math.max(a[5], b[5]),
    ];
  }

  function colorOf(name, index) {
    if (name.split('~')[0].trim() === 'Board') return [0.63, 0.69, 0.58];
    const palette = [
      [0.72, 0.75, 0.79], [0.66, 0.71, 0.80], [0.78, 0.73, 0.64],
      [0.61, 0.70, 0.72], [0.76, 0.68, 0.70], [0.70, 0.76, 0.66],
    ];
    return palette[index % palette.length];
  }

  function buildNativeScene(payloadBuffer, sourceName) {
    const view = new DataView(payloadBuffer);
    const magic = String.fromCharCode(view.getUint8(0), view.getUint8(1), view.getUint8(2), view.getUint8(3));
    if (magic !== 'TSM2') throw new Error('统一场景内核数据头无效');
    const headerLength = view.getUint32(4, true);
    const headerText = new TextDecoder().decode(new Uint8Array(payloadBuffer, 8, headerLength));
    const header = JSON.parse(headerText);
    const dataStart = 8 + headerLength;

    const boardPart = header.parts.find((part) => part.board) || header.parts[0];
    if (!boardPart) throw new Error('STEP 中没有可显示的网格');
    const offset = [boardPart.bbox[0], boardPart.bbox[1], boardPart.bbox[2]];

    function meshOf(part) {
      const sourcePositions = new Float32Array(payloadBuffer, dataStart + part.v_off, part.vertices * 3);
      const positions = new Float32Array(sourcePositions.length);
      for (let index = 0; index < sourcePositions.length; index += 3) {
        positions[index] = sourcePositions[index] - offset[0];
        positions[index + 1] = sourcePositions[index + 2] - offset[2];
        positions[index + 2] = sourcePositions[index + 1] - offset[1];
      }
      const indices = new Uint32Array(payloadBuffer, dataStart + part.i_off, part.triangles * 3);
      const colors = new Float32Array(positions.length);
      if (Number.isInteger(part.c_off)) {
        const sourceColors = new Float32Array(payloadBuffer, dataStart + part.c_off, part.vertices * 3);
        colors.set(sourceColors);
      } else {
        const color = colorOf(part.name, part.board ? 0 : header.parts.indexOf(part));
        for (let index = 0; index < positions.length; index += 3) {
          colors[index] = color[0];
          colors[index + 1] = color[1];
          colors[index + 2] = color[2];
        }
      }
      return {
        positions,
        indices,
        colors,
        bbox: bboxOf(positions),
        triangles: indices.length / 3,
      };
    }

    const board = meshOf(boardPart);
    const parts = [];
    let triangleCount = board.triangles;
    let meshCount = 1;
    for (const part of header.parts) {
      if (part === boardPart) continue;
      const mesh = meshOf(part);
      parts.push({
        reference: part.ref || part.name.split('~')[0].trim() || part.name,
        role: part.role || 'mechanical',
        matched: !!part.matched,
        meshes: [mesh],
        bbox: mesh.bbox,
      });
      triangleCount += mesh.triangles;
      meshCount += 1;
    }

    return {
      source: sourceName,
      board,
      parts,
      boardBox: board.bbox,
      triangleCount,
      meshCount,
      referenceCount: header.reference_count ?? 0,
      field: header.field || null,
      native: {
        elapsedMs: header.elapsed_ms,
        skipped: header.skipped?.length || 0,
        warnings: header.warnings || [],
      },
    };
  }

  function asArrayBuffer(payload) {
    if (payload instanceof ArrayBuffer) return payload;
    if (ArrayBuffer.isView(payload)) return payload.buffer;
    if (Array.isArray(payload)) return Uint8Array.from(payload).buffer;
    throw new Error('无法识别原生 STEP 返回数据');
  }

  async function loadNative(path, token, context) {
    const invoke = window.__TAURI__?.core?.invoke;
    showLoading(context.fieldCsvPath ? 'solidcore 读取 STEP 并叠加温度场…' : 'solidcore 读取并三角化 STEP…');
    setStatus('STEP 3D · solidcore 原生内核');
    const payload = await invoke('read_step_mesh', {
      path,
      irPath: context.irPath || null,
      fieldCsvPath: context.fieldCsvPath || null,
    });
    if (token !== loadToken) return;
    const scene = buildNativeScene(asArrayBuffer(payload), path.split(/[\\/]/).pop() || path);
    uploadScene(scene);
    hideLoading();
    markViewButton('iso');
    if (visible) start();
    else show();
  }

  async function load(path, options = {}) {
    if (!path) {
      clear();
      setStatus('未选择 STEP 文件');
      return;
    }
    const context = {
      irPath: options.irPath || '',
      fieldCsvPath: options.fieldCsvPath || '',
    };
    const signature = `${path}|${context.irPath}|${context.fieldCsvPath}`;
    if (!options.force && currentPath === path && currentSignature === signature && scene) {
      show();
      return;
    }
    const invoke = window.__TAURI__?.core?.invoke;
    if (!invoke) {
      fail('当前页面不在 Tauri 客户端内，无法读取本地 STEP');
      return;
    }
    const token = loadToken + 1;
    loadToken = token;
    currentPath = path;
    currentSignature = signature;
    deleteSceneObjects();
    scene = null;
    hideLoading();
    showLoading('读取 STEP 文件…');
    setStatus('STEP 3D · 读取文件');
    try {
      await loadNative(path, token, context);
    } catch (error) {
      if (token !== loadToken) return;
      clear();
      fail(error?.message || String(error));
    }
  }

  function bind() {
    canvas.addEventListener('contextmenu', (event) => event.preventDefault());
    canvas.addEventListener('pointerdown', (event) => {
      canvas.setPointerCapture(event.pointerId);
      canvas.dataset.dragX = event.clientX;
      canvas.dataset.dragY = event.clientY;
      canvas.dataset.dragging = '1';
    });
    canvas.addEventListener('pointermove', (event) => {
      if (canvas.dataset.dragging !== '1') return;
      const dx = event.clientX - Number(canvas.dataset.dragX || 0);
      const dy = event.clientY - Number(canvas.dataset.dragY || 0);
      cam.yaw -= dx * 0.0065;
      cam.pitch = clamp(cam.pitch + dy * 0.0055, -1.50, 1.50);
      canvas.dataset.dragX = event.clientX;
      canvas.dataset.dragY = event.clientY;
      renderNow();
    });
    const endDrag = () => {
      canvas.dataset.dragging = '0';
    };
    canvas.addEventListener('pointerup', endDrag);
    canvas.addEventListener('pointercancel', endDrag);
    canvas.addEventListener('wheel', (event) => {
      event.preventDefault();
      if (!scene) return;
      cam.dist = clamp(cam.dist * Math.exp(event.deltaY * 0.0009), 12, 420);
      renderNow();
    }, { passive: false });
    canvas.addEventListener('dblclick', () => {
      if (scene) {
        fitCamera();
        markViewButton('fit');
        renderNow();
      }
    });
    for (const button of pane.querySelectorAll('[data-step-view]')) {
      button.addEventListener('click', () => setView(button.dataset.stepView));
    }
  }

  bind();
  setStatus('STEP 3D · 等待加载');
  hideLoading();

  window.StepView = {
    load,
    show,
    hide,
    clear,
    reset: clear,
    clearScene: clear,
    isLoaded: (path) => currentPath === path && !!scene,
    fit: () => {
      if (scene) {
        fitCamera();
        markViewButton('fit');
        renderNow();
      }
    },
  };
})();
