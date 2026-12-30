(() => {
  const $ = (id) => document.getElementById(id);
  let ws = null;
  let devices = [];
  let selectedId = localStorage.getItem("jr_device") || "";
  let currentMode = localStorage.getItem("jr_mode") || "touch";
  let pairingDeviceId = null;
  let activeHoldKey = null;
  let audioCtx = null;

  const prefHaptic = $("prefHaptic");
  const prefSound = $("prefSound");
  const prefJustinForce = $("prefJustinForce");
  prefHaptic.checked = localStorage.getItem("jr_haptic") !== "0";
  prefSound.checked = localStorage.getItem("jr_sound") === "1";
  prefJustinForce.checked = localStorage.getItem("jr_justin") === "1";

  function feedback(strong = false) {
    if (prefHaptic.checked) {
      const sw = $("tapticSwitch");
      if (sw) {
        sw.checked = !sw.checked;
        sw.click();
      }
    }
    if (prefSound.checked) {
      try {
        audioCtx = audioCtx || new (window.AudioContext || window.webkitAudioContext)();
        const osc = audioCtx.createOscillator();
        const gain = audioCtx.createGain();
        osc.frequency.value = strong ? 520 : 760;
        gain.gain.value = 0.03;
        osc.connect(gain);
        gain.connect(audioCtx.destination);
        osc.start();
        osc.stop(audioCtx.currentTime + 0.025);
      } catch (_) {}
    }
  }

  function showToast(msg) {
    const el = $("toast");
    el.textContent = msg;
    el.classList.remove("hidden");
    clearTimeout(showToast._t);
    showToast._t = setTimeout(() => el.classList.add("hidden"), 2200);
  }

  function sendWs(payload) {
    if (ws && ws.readyState === WebSocket.OPEN) {
      ws.send(JSON.stringify(payload));
      return true;
    }
    return false;
  }

  function sendKey(code, dir = "short") {
    if (!selectedId) return showToast("Hãy chọn hoặc ghép đôi TV trước");
    feedback(dir !== "short");
    sendWs({ type: "key", deviceId: selectedId, code, dir });
  }

  function releaseHold() {
    if (activeHoldKey) {
      const code = activeHoldKey;
      activeHoldKey = null;
      sendWs({ type: "key", deviceId: selectedId, code, dir: "up" });
    }
  }

  function setMode(mode) {
    currentMode = mode;
    localStorage.setItem("jr_mode", mode);
    $("segTouch").classList.toggle("active", mode === "touch");
    $("segDpad").classList.toggle("active", mode === "dpad");
    $("touchpad").classList.toggle("hidden", mode !== "touch");
    $("dpad").classList.toggle("hidden", mode !== "dpad");
  }
  setMode(currentMode);

  $("segTouch").onclick = () => { feedback(); setMode("touch"); };
  $("segDpad").onclick = () => { feedback(); setMode("dpad"); };

  function renderDevices() {
    const strip = $("deviceStrip");
    strip.innerHTML = "";
    if (!selectedId && devices.length > 0) {
      selectedId = devices[0].id;
      localStorage.setItem("jr_device", selectedId);
    }
    devices.forEach((d) => {
      const btn = document.createElement("button");
      btn.className = "dev-pill" + (d.id === selectedId ? " active" : "");
      btn.textContent = d.name + (d.paired ? "" : " (Chưa ghép)");
      btn.onclick = () => {
        selectedId = d.id;
        localStorage.setItem("jr_device", selectedId);
        renderDevices();
        sendWs({ type: "select_device", deviceId: selectedId });
      };
      strip.appendChild(btn);
    });
    renderPairList();
  }

  function renderPairList() {
    const list = $("pairList");
    list.innerHTML = "";
    if (devices.length === 0) {
      list.innerHTML = '<div class="pin-label">Chưa tìm thấy TV nào. Nhập IP TV bên dưới hoặc bấm Quét lại Wi-Fi.</div>';
      return;
    }
    devices.forEach((d) => {
      const row = document.createElement("div");
      row.className = "pair-item";
      const info = document.createElement("div");
      const title = document.createElement("strong");
      title.textContent = d.name;
      const meta = document.createElement("div");
      meta.className = "pin-label";
      const macPart = d.mac_address ? ` · MAC ${d.mac_address}` : "";
      meta.textContent = `${d.host} · ${d.paired ? "Đã ghép đôi" : "Chưa ghép"}${macPart}`;
      info.appendChild(title);
      info.appendChild(meta);
      row.appendChild(info);
      const macBtn = document.createElement("button");
      macBtn.className = "kb-btn ghost";
      macBtn.textContent = "MAC";
      macBtn.onclick = async () => {
        const input = prompt("Nhập địa chỉ MAC của TV để bật nguồn (VD: AA:BB:CC:DD:EE:FF):", d.mac_address || "");
        if (input === null) return;
        const res = await fetch(`/api/devices/${encodeURIComponent(d.id)}`, {
          method: "PATCH",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ mac_address: input.trim() }),
        });
        const data = await res.json().catch(() => ({}));
        if (!res.ok) {
          showToast(data.error || "Địa chỉ MAC không hợp lệ");
        } else {
          showToast(input.trim() ? `Đã lưu MAC ${data.mac_address}` : "Đã xóa MAC");
          await refreshDevices();
        }
      };
      row.appendChild(macBtn);
      const btn = document.createElement("button");
      btn.className = "kb-btn " + (d.paired ? "ghost" : "primary");
      btn.textContent = d.paired ? "Ghép lại" : "Ghép đôi";
      btn.onclick = () => startPairing(d);
      row.appendChild(btn);
      list.appendChild(row);
    });
  }

  async function startPairing(dev) {
    pairingDeviceId = dev.id;
    $("pinLabel").textContent = `Đang mở kết nối ghép đôi ${dev.name}...`;
    $("pinBox").classList.remove("hidden");
    const res = await fetch(`/api/devices/${encodeURIComponent(dev.id)}/pair/start`, { method: "POST" });
    const data = await res.json();
    if (!res.ok) {
      $("pinLabel").textContent = data.error || "Không kết nối được TV";
      return;
    }
    if (data.mode === "tv_prompt") {
      $("pinLabel").textContent = `Hãy nhìn màn hình ${dev.name} và bấm "Cho phép (Allow)"`;
      $("pinInput").classList.add("hidden");
      $("btnFinishPin").classList.add("hidden");
      selectedId = dev.id;
      localStorage.setItem("jr_device", selectedId);
      sendWs({ type: "select_device", deviceId: selectedId });
      return;
    }
    $("pinInput").classList.remove("hidden");
    $("btnFinishPin").classList.remove("hidden");
    $("pinLabel").textContent = `Nhập mã 6 ký tự trên màn hình ${dev.name}:`;
    $("pinInput").value = "";
    $("pinInput").focus();
  }

  $("btnFinishPin").onclick = async () => {
    if (!pairingDeviceId) return;
    const pin = $("pinInput").value.trim().toUpperCase();
    const res = await fetch(`/api/devices/${encodeURIComponent(pairingDeviceId)}/pair/finish`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ pin }),
    });
    const data = await res.json();
    if (!res.ok) {
      showToast(data.error || "Mã PIN không đúng");
      return;
    }
    $("pinBox").classList.add("hidden");
    $("pairModal").classList.add("hidden");
    selectedId = pairingDeviceId;
    localStorage.setItem("jr_device", selectedId);
    showToast("Ghép đôi thành công!");
    await refreshDevices();
    sendWs({ type: "select_device", deviceId: selectedId });
  };

  async function refreshDevices() {
    const res = await fetch("/api/devices");
    if (res.ok) {
      devices = await res.json();
      renderDevices();
    }
  }

  // Touchpad velocity gesture engine
  const pad = $("touchpad");
  let tpStart = null;
  let tpHoldTimer = null;
  let tpMoved = false;

  function showRipple(x, y) {
    const r = $("touchRipple");
    const rect = pad.getBoundingClientRect();
    r.style.left = `${x - rect.left}px`;
    r.style.top = `${y - rect.top}px`;
    r.classList.remove("show");
    void r.offsetWidth;
    r.classList.add("show");
    setTimeout(() => r.classList.remove("show"), 220);
  }

  pad.addEventListener("pointerdown", (e) => {
    e.preventDefault();
    pad.setPointerCapture(e.pointerId);
    tpStart = { x: e.clientX, y: e.clientY, lastX: e.clientX, lastY: e.clientY };
    tpMoved = false;
    tpHoldTimer = setTimeout(() => {
      if (!tpMoved && tpStart) {
        activeHoldKey = "DPAD_CENTER";
        sendKey("DPAD_CENTER", "down");
        tpMoved = true;
      }
    }, 420);
  });

  pad.addEventListener("pointermove", (e) => {
    if (!tpStart) return;
    const dx = e.clientX - tpStart.lastX;
    const dy = e.clientY - tpStart.lastY;
    const thresh = 28;
    if (Math.abs(dx) >= thresh || Math.abs(dy) >= thresh) {
      clearTimeout(tpHoldTimer);
      tpMoved = true;
      if (Math.abs(dx) > Math.abs(dy)) {
        sendKey(dx > 0 ? "DPAD_RIGHT" : "DPAD_LEFT", "short");
      } else {
        sendKey(dy > 0 ? "DPAD_DOWN" : "DPAD_UP", "short");
      }
      tpStart.lastX = e.clientX;
      tpStart.lastY = e.clientY;
    }
  });

  const endTouch = (e) => {
    clearTimeout(tpHoldTimer);
    if (activeHoldKey === "DPAD_CENTER") {
      releaseHold();
    } else if (tpStart && !tpMoved) {
      showRipple(e.clientX, e.clientY);
      sendKey("DPAD_CENTER", "short");
    }
    tpStart = null;
  };
  pad.addEventListener("pointerup", endTouch);
  pad.addEventListener("pointercancel", () => { clearTimeout(tpHoldTimer); releaseHold(); tpStart = null; });

  // Buttons with tap or hold
  document.querySelectorAll("[data-key]").forEach((btn) => {
    btn.addEventListener("click", () => sendKey(btn.dataset.key, "short"));
  });
  document.querySelectorAll("[data-hold]").forEach((btn) => {
    btn.addEventListener("pointerdown", (e) => {
      e.preventDefault();
      btn.setPointerCapture(e.pointerId);
      activeHoldKey = btn.dataset.hold;
      sendKey(activeHoldKey, "down");
    });
    btn.addEventListener("pointerup", releaseHold);
    btn.addEventListener("pointercancel", releaseHold);
    btn.addEventListener("lostpointercapture", releaseHold);
  });
  document.querySelectorAll("[data-launch]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (!selectedId) return showToast("Hãy chọn TV trước");
      feedback();
      sendWs({ type: "launch_app", deviceId: selectedId, link: btn.dataset.launch });
    });
  });
  document.querySelectorAll("[data-justin]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (!selectedId) return;
      feedback();
      const val = btn.dataset.val ? Number(btn.dataset.val) : undefined;
      sendWs({ type: "justin_cmd", deviceId: selectedId, action: btn.dataset.justin, value: val });
    });
  });

  // Modals & Keyboard
  $("btnKeyboard").onclick = () => { $("kbModal").classList.remove("hidden"); $("kbInput").focus(); };
  $("closeKb").onclick = () => $("kbModal").classList.add("hidden");
  $("btnAddPair").onclick = () => { refreshDevices(); $("pairModal").classList.remove("hidden"); };
  $("closePair").onclick = () => $("pairModal").classList.add("hidden");
  $("btnPrefs").onclick = () => $("prefsModal").classList.remove("hidden");
  $("closePrefs").onclick = () => $("prefsModal").classList.add("hidden");

  prefHaptic.onchange = () => localStorage.setItem("jr_haptic", prefHaptic.checked ? "1" : "0");
  prefSound.onchange = () => localStorage.setItem("jr_sound", prefSound.checked ? "1" : "0");
  prefJustinForce.onchange = () => {
    localStorage.setItem("jr_justin", prefJustinForce.checked ? "1" : "0");
    $("justinBar").classList.toggle("hidden", !prefJustinForce.checked);
  };

  $("btnSendIme").onclick = () => {
    const val = $("kbInput").value;
    if (!val) return;
    feedback();
    sendWs({ type: "text", deviceId: selectedId, value: val, mode: "auto", submit: false });
    $("kbInput").value = "";
  };
  const btnSendKeys = $("btnSendKeys");
  if (btnSendKeys) {
    btnSendKeys.onclick = () => {
      const val = $("kbInput").value;
      if (!val) return;
      feedback();
      sendWs({ type: "text", deviceId: selectedId, value: val, mode: "keys", submit: false });
      $("kbInput").value = "";
    };
  }
  $("btnSearchJustin").onclick = () => {
    const val = $("kbInput").value.trim();
    if (!val) return;
    feedback();
    sendWs({ type: "text", deviceId: selectedId, value: val, mode: "justin_search" });
    $("kbInput").value = "";
    $("kbModal").classList.add("hidden");
  };

  $("addTvForm").onsubmit = async (e) => {
    e.preventDefault();
    const protocol = $("addProto").value;
    const name = $("addName").value.trim();
    const host = $("addHost").value.trim();
    const mac = $("addMac")?.value.trim() || "";
    const payload = { name, host, protocol };
    if (mac) payload.mac_address = mac;
    const res = await fetch("/api/devices/add", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    });
    if (res.ok) {
      $("addName").value = "";
      $("addHost").value = "";
      if ($("addMac")) $("addMac").value = "";
      await refreshDevices();
    } else {
      const data = await res.json().catch(() => ({}));
      showToast(data.error || "Không thể thêm TV");
    }
  };
  $("btnRescan").onclick = async () => {
    await fetch("/api/devices/scan", { method: "POST" });
    setTimeout(refreshDevices, 900);
    showToast("Đang quét TV trong Wi-Fi...");
  };

  function connectWs() {
    if (ws && (ws.readyState === WebSocket.OPEN || ws.readyState === WebSocket.CONNECTING)) return;
    const proto = location.protocol === "https:" ? "wss" : "ws";
    ws = new WebSocket(`${proto}://${location.host}/ws`);
    ws.onopen = () => {
      $("offlineBanner")?.classList.add("hidden");
      if (selectedId) sendWs({ type: "select_device", deviceId: selectedId });
    };
    ws.onmessage = (ev) => {
      const msg = JSON.parse(ev.data);
      if (msg.type === "devices") {
        devices = msg.devices || [];
        renderDevices();
      } else if (msg.type === "state" && msg.state && msg.state.deviceId === selectedId) {
        const s = msg.state;
        const dot = $("statusDot");
        dot.className = "dot " + (s.connected ? "ok" : s.connecting ? "" : "err");
        $("statusText").textContent = s.connected
          ? (s.currentApp ? `Đã nối · ${s.currentApp.split(".").pop()}` : "Đã kết nối mượt")
          : (s.lastError || "Đang kết nối tới TV...");
        if (typeof s.volumeLevel === "number") {
          $("volText").textContent = s.volumeMuted ? "Tắt tiếng" : `Âm lượng ${s.volumeLevel}/${s.volumeMax || 100}`;
        }
      } else if (msg.type === "justin_state") {
        const j = msg.status;
        const show = (j && j.active) || prefJustinForce.checked;
        $("justinBar").classList.toggle("hidden", !show);
        if (j && j.active) {
          $("justinTitle").textContent = j.title || "Justin TV";
          $("btnJustinSub").textContent = j.activeSub ? `💬 ${j.activeSub}` : "💬 Phụ đề";
          $("btnJustinAiSub").classList.toggle("active", !!j.aiSubActive);
          $("btnJustinDub").classList.toggle("active", !!j.dubEnabled);
          $("btnJustinPlay").textContent = j.isPlaying ? "⏸" : "⏯";
        }
      } else if (msg.type === "toast") {
        showToast(msg.message);
      }
    };
    ws.onclose = () => {
      $("statusDot").className = "dot err";
      $("offlineBanner")?.classList.remove("hidden");
      setTimeout(connectWs, 300);
    };
  }

  document.addEventListener("visibilitychange", () => {
    if (document.hidden) {
      releaseHold();
    } else {
      connectWs();
    }
  });
  window.addEventListener("pageshow", connectWs);

  refreshDevices().then(connectWs);
})();
