// 录音状态由 Rust 持有，切换书签页或最小化都不影响采集。
(() => {
  const tab = $("#recTab"), page = $("#recPage"), main = $("#recMain"), pause = $("#recPause");
  const modes = [...document.querySelectorAll("[data-mode]")].filter(b => b instanceof HTMLButtonElement);
  const names = [$("#speaker"), $("#microphone")], confirmBox = $("#recConfirm");
  let mode = "both", active = false, paused = false, busy = false, timer, player;
  const selected = ["", ""];
  let devices = [[["", "检测中…"]], [["", "检测中…"]]], lastStatus, serial = 0;

  function clock(seconds) {
    const t = Math.floor(seconds);
    const parts = [Math.floor(t / 60) % 60, t % 60];
    if (t >= 3600) parts.unshift(Math.floor(t / 3600));
    return parts.map(v => String(v).padStart(2, "0")).join(":");
  }
  function error(reason) {
    $("#recError").textContent = messageText(reason);
    $("#recError").hidden = !reason;
    if (reason && page.hidden) showToast(messageText(reason));
  }
  function display() {
    const time = clock((lastStatus?.ms || 0) / 1000);
    $("#recLabel").textContent = "录音" + (active ? (paused ? " Ⅱ " : " ") + time : "");
    tab.classList.toggle("live", active);
    main.classList.toggle("live", active);
    main.textContent = active ? "停止并保存" : "开始录音";
    main.disabled = pause.disabled = busy;
    pause.hidden = !active;
    pause.textContent = paused ? "继续" : "暂停";
    $("#recTime").textContent = time;
    $("#recState").textContent = active ? (paused ? "已暂停" : lastStatus.name ? "录音中" : "正在连接设备") :
      lastStatus?.error ? "已停止" : lastStatus?.ms ? "已保存" : "准备就绪";
    for (const button of modes) {
      button.setAttribute("aria-pressed", String(mode === button.dataset.mode));
      button.disabled = active || busy;
    }
    names.forEach((label, i) => {
      const off = mode === (i ? "system" : "mic");
      label.parentElement.classList.toggle("off", off);
      const options = off ? [["", "未启用"]] : active && lastStatus.devices[i]
        ? [[selected[i], lastStatus.devices[i]]] : devices[i];
      const key = JSON.stringify(options);
      if (label.dataset.options !== key) {
        label.replaceChildren(...options.map(([id,name]) => new Option(name,id)));
        label.dataset.options = key;
        label.value = off ? "" : selected[i];
      }
      label.disabled = off || active || busy;
      label.title = label.selectedOptions[0]?.textContent || "";
      label.nextElementSibling.value = Math.sqrt(Math.min(1, lastStatus?.peaks[i] || 0));
    });
  }
  async function update() {
    const id = ++serial;
    clearTimeout(timer);
    try {
      const s = await invoke("recording_status");
      if (id !== serial) return;
      const ended = active && !s.active;
      if (s.active) mode = s.mode;
      active = s.active;
      paused = s.paused;
      lastStatus = s;
      display();
      if (s.error) error(s.error);
      if (ended) {
        if (!s.error) showToast("录音已保存");
        await list();
      }
    } catch (e) { error(e); }
    finally {
      if (id === serial && active) timer = setTimeout(update, page.hidden ? 400 : 90);
    }
  }
  async function control(action) {
    if (busy) return;
    busy = true;
    error("");
    display();
    try {
      if (action === "start") {
        player?.pause();
        await invoke("recording_start", {mode, devices:selected});
        active = true;
      } else await invoke("recording_control", {action});
      await update();
    } catch (e) { error(e); }
    finally { busy = false; display(); }
  }
  function closePlayer() {
    if (!player) return;
    player.pause();
    player.removeAttribute("src");
    player.load();
    player.remove();
    player = null;
  }
  async function play(entry, name) {
    if (player?.parentElement === entry) {
      if (player.paused) await player.play();
      else player.pause();
      return;
    }
    const path = await invoke("recording_play", { name });
    closePlayer();
    const audio = document.createElement("audio");
    player = audio;
    audio.controls = true;
    audio.src = window.__TAURI__.core.convertFileSrc(path);
    audio.onerror = () => error("无法试听，请检查录音文件是否可用");
    entry.append(audio);
    await audio.play();
  }
  async function list() {
    try {
      const records = await invoke("recording_list");
      closePlayer();
      $("#recCount").textContent = "本地录音 · " + records.length;
      const root = $("#recList");
      root.replaceChildren();
      if (!records.length) root.innerHTML = "<p>录音会自动保存到本机</p>";
      for (const r of records) {
        const entry = document.createElement("article");
        entry.className = "rec-entry";
        const size = r.bytes < 1e6 ? Math.ceil(r.bytes / 1000) + " 千字节" : (r.bytes / 1e6).toFixed(1) + " 兆";
        const date = new Date(r.created).toLocaleString("zh-CN", {hour12:false});
        entry.innerHTML = '<header><b></b><time></time></header><div class="rec-actions"><span></span>' +
          '<button class="soft-button">试听</button><button class="text-button">打开位置</button>' +
          '<button class="text-button">删除</button></div>';
        entry.querySelector("b").textContent = r.name;
        entry.querySelector("time").textContent = clock(r.seconds);
        entry.querySelector("span").textContent = date + " · " + size;
        const [listen, locate, remove] = entry.querySelectorAll("button");
        listen.onclick = () => play(entry, r.name).catch(error);
        locate.onclick = () => invoke("recording_locate", {name:r.name}).catch(error);
        remove.onclick = () => {
          $("#recTarget").textContent = r.name;
          confirmBox.returnValue = "";
          confirmBox.showModal();
        };
        root.append(entry);
      }
    } catch (e) { error(e); }
  }
  confirmBox.onclose = async () => {
    if (confirmBox.returnValue !== "delete") return;
    try {
      closePlayer();
      await invoke("recording_delete", { name: $("#recTarget").textContent });
      await list();
      showToast("录音已删除");
    } catch (e) { error(e); }
  };
  $("#bookTab").onclick = () => switchPage(true);
  tab.onclick = () => switchPage(false);
  async function switchPage(books) {
    page.hidden = books;
    $("#bookPage").hidden = !page.hidden;
    $(".app-shell").classList.toggle("record-view", !page.hidden);
    tab.setAttribute("aria-expanded", String(!page.hidden));
    $("#bookTab").setAttribute("aria-pressed", String(books));
    window.scrollTo(0,0);
    display();
    if (page.hidden) { closePlayer(); return; }
    await update();
    await list();
    try { devices = await invoke("audio_devices");
      devices.forEach((options,i) => {
        if (!options.some(([id]) => id === selected[i])) selected[i] = "";
      });
      display(); } catch (e) { error(e); }
  };
  names.forEach((label,i) => {
    label.onchange = () => { selected[i] = label.value; error(""); display(); };
  });
  for (const b of modes) b.onclick = () => { mode = b.dataset.mode; error(""); display(); };
  main.onclick = () => control(active ? "stop" : "start");
  pause.onclick = () => control(paused ? "resume" : "pause");
  update();
})();
