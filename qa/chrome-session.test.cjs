// Isolated Chrome runtime check. Native messaging boundary is recorded, not registered.
const { test } = require('node:test');
const assert = require('node:assert/strict');
const { spawn } = require('node:child_process');
const fs = require('node:fs/promises');
const os = require('node:os');
const path = require('node:path');
const { once } = require('node:events');

test('Chrome loads extension and reads consented HTTPS cookies on port 2083', { timeout: 30000 }, async () => {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), 'rdlm-chrome-session-'));
  const extension = path.join(root, 'extension');
  await fs.cp(path.resolve(__dirname, '../browser-extension'), extension, { recursive: true });
  const manifestPath = path.join(extension, 'manifest.json');
  const manifest = JSON.parse(await fs.readFile(manifestPath, 'utf8'));
  // Install-time fixture permissions avoid automating Chrome's private permission prompt.
  manifest.permissions.push('cookies');
   manifest.host_permissions = [...new Set([...(manifest.host_permissions || []), 'https://panel.example.test/*'])];
  await fs.writeFile(manifestPath, JSON.stringify(manifest));
  const chrome = spawn('C:/Program Files/Google/Chrome/Application/chrome.exe', [
    '--headless=new', '--remote-debugging-pipe', '--enable-unsafe-extension-debugging',
    `--user-data-dir=${path.join(root, 'profile')}`, '--no-first-run', '--no-default-browser-check',
    'about:blank',
  ], { stdio: ['ignore', 'ignore', 'pipe', 'pipe', 'pipe'], windowsHide: true });
  const exited = once(chrome, 'close');
  let stderr = '';
  chrome.stderr.on('data', chunk => { stderr += chunk; });
  let sequence = 0, buffer = '';
  let onEvent = () => {};
  const pending = new Map();
  chrome.stdio[4].on('data', chunk => {
    buffer += chunk;
    let end;
    while ((end = buffer.indexOf('\0')) !== -1) {
      const message = JSON.parse(buffer.slice(0, end));
      buffer = buffer.slice(end + 1);
      if (message.method) onEvent(message);
      const task = pending.get(message.id);
      if (task) {
        pending.delete(message.id);
        message.error ? task.reject(Error(JSON.stringify(message.error))) : task.resolve(message.result);
      }
    }
  });
  function cdp(method, params = {}, sessionId) {
    return new Promise((resolve, reject) => {
      const id = ++sequence;
      const timeout = setTimeout(() => {
        pending.delete(id);
        reject(Error(`CDP timeout: ${method}: ${stderr.slice(-2000)}`));
      }, 15000);
      pending.set(id, {
        resolve(value) { clearTimeout(timeout); resolve(value); },
        reject(error) { clearTimeout(timeout); reject(error); },
      });
      chrome.stdio[3].write(JSON.stringify({ id, method, params, ...(sessionId ? { sessionId } : {}) }) + '\0');
    });
  }
  try {
    const { id } = await cdp('Extensions.loadUnpacked', { path: extension });
    const popupTarget = await cdp('Target.createTarget', { url: `chrome-extension://${id}/popup.html` });
    const popupSession = await cdp('Target.attachToTarget', { targetId: popupTarget.targetId, flatten: true });
    await cdp('Emulation.setDeviceMetricsOverride', { width: 368, height: 720, deviceScaleFactor: 1, mobile: false }, popupSession.sessionId);
    const popupCheck = await cdp('Runtime.evaluate', { expression: `(async () => {
      if (document.readyState !== 'complete') await new Promise(resolve => addEventListener('load', resolve, {once:true}));
      await document.fonts.ready;
      const add = document.querySelector('#add').getBoundingClientRect();
      return { width: document.body.getBoundingClientRect().width,
        scrollWidth: document.documentElement.scrollWidth, viewport: innerWidth,
        addBottom: add.bottom, height: innerHeight, font: getComputedStyle(document.body).fontFamily };
    })()`, awaitPromise: true, returnByValue: true }, popupSession.sessionId);
    assert.equal(popupCheck.exceptionDetails, undefined);
    assert.equal(popupCheck.result.value.width, 368);
    assert.ok(popupCheck.result.value.scrollWidth <= popupCheck.result.value.viewport, 'popup has no horizontal overflow');
    assert.ok(popupCheck.result.value.addBottom <= popupCheck.result.value.height, 'send action visible without scrolling');
    for (const theme of ['light', 'dark']) {
      await cdp('Runtime.evaluate', { expression: `document.documentElement.dataset.theme = '${theme}'` }, popupSession.sessionId);
      const image = await cdp('Page.captureScreenshot', { format: 'png' }, popupSession.sessionId);
      const output = path.join(os.tmpdir(), 'opencode', `rdlm-popup-b-${theme}.png`);
      await fs.mkdir(path.dirname(output), { recursive: true });
      await fs.writeFile(output, Buffer.from(image.data, 'base64'));
    }
    console.log('Popup B real extension page:', popupCheck.result.value);
    const popupActions = await cdp('Runtime.evaluate', { expression: `(async () => {
      const actions = [], messages = [];
      const state = {ok:true, enabled:true, scope:'sites', sitePatterns:[], excludedSites:[], globalPermission:false};
      chrome.runtime.sendMessage = async message => {
        messages.push(message);
        if (message.action === 'settings:setSite') {
          const pattern = 'https://panel.example.test/*';
          state.sitePatterns = message.enabled ? [pattern] : [];
          state.excludedSites = message.enabled ? [] : [pattern];
        }
        if (message.action.startsWith('settings:')) return state;
        if (message.action === 'approval:open') return {ok:true,opened:true};
        throw Error('Unexpected popup action: ' + message.action);
      };
      chrome.tabs.query = async () => [{url:'https://panel.example.test:2083/files'}];
      chrome.permissions.request = async () => true;
      for (const mode of ['light', 'dark', 'system']) {
        const picker = document.querySelector('#appearance');
        picker.value = mode; picker.dispatchEvent(new Event('change'));
        if (document.documentElement.dataset.theme !== mode) throw Error('theme did not change');
        actions.push('theme:' + mode);
      }
      for (const details of document.querySelectorAll('details')) {
        details.querySelector('summary').click();
        if (!details.open) throw Error('details did not open');
        details.querySelector('summary').click();
        if (details.open) throw Error('details did not close');
        actions.push('details:' + details.querySelector('summary').textContent);
      }
       const capture = document.querySelector('#site-capture');
      capture.checked = true; capture.dispatchEvent(new Event('change'));
      while (capture.disabled) await new Promise(resolve => setTimeout(resolve, 0));
      if (!capture.checked || !state.sitePatterns.length) throw Error('site choice not displayed');
      capture.checked = false; capture.dispatchEvent(new Event('change'));
      while (capture.disabled) await new Promise(resolve => setTimeout(resolve, 0));
      actions.push('capture:on/off');
      document.querySelector('#url').value = 'https://panel.example.test/file.zip';
       for (const id of ['add']) {
        const button = document.getElementById(id); button.click();
        while (button.disabled) await new Promise(resolve => setTimeout(resolve, 0));
        actions.push(id + ':' + document.querySelector('#status').textContent);
      }
      document.querySelector('#url').value = 'http://panel.example.test/private.zip';
      document.querySelector('#add').click();
      while (document.querySelector('#add').disabled) await new Promise(resolve => setTimeout(resolve, 0));
       const approvals = messages.filter(message => message.action === 'approval:open');
       if (approvals.length !== 2 || approvals.some(message => 'useSession' in message)) throw Error('manual popup must defer session consent to approval');
       actions.push('manual HTTP/HTTPS: approval only, no session access');
      return {actions, messages};
    })()`, awaitPromise: true, returnByValue: true }, popupSession.sessionId);
    assert.equal(popupActions.exceptionDetails, undefined, JSON.stringify(popupActions.exceptionDetails));
    assert.deepEqual(popupActions.result.value.messages.filter(message => message.action !== 'settings:get').map(message => message.action), ['settings:setSite', 'settings:setSite', 'approval:open', 'approval:open']);
    console.log('Popup control click-through (native/permission/tab boundaries mocked):', popupActions.result.value.actions);
    await cdp('Target.closeTarget', { targetId: popupTarget.targetId });
    const { targetId } = await cdp('Target.createTarget', { url: `chrome-extension://${id}/confirm.html?id=999` });
    const { sessionId } = await cdp('Target.attachToTarget', { targetId, flatten: true });
    await cdp('Network.setCookie', { name: 'session', value: 'CHROME_FIXTURE_ONLY',
      url: 'https://panel.example.test:2083/cpsess123456/download', secure: true, httpOnly: true,
      path: '/cpsess123456/', sameSite: 'Lax',
    }, sessionId);
    let worker;
    for (let attempt = 0; attempt < 50 && !worker; attempt++) {
      const { targetInfos } = await cdp('Target.getTargets');
      worker = targetInfos.find(target => target.type === 'service_worker' && target.url.startsWith(`chrome-extension://${id}/`));
      if (!worker) await new Promise(resolve => setTimeout(resolve, 100));
    }
    assert.ok(worker, 'production extension service worker started');
    const attached = await cdp('Target.attachToTarget', { targetId: worker.targetId, flatten: true });
    await cdp('Runtime.enable', {}, attached.sessionId);
    await cdp('Runtime.runIfWaitingForDebugger', {}, attached.sessionId);
    const result = await cdp('Runtime.evaluate', { expression: `(async () => {
      const sent = [];
      chrome.runtime.sendNativeMessage = async (host, message) => {
        sent.push({ host, action: message.content.action, payload: JSON.parse(message.content.payload) });
        return { content: { isError: false, payload: 'true' } };
      };
      const url = 'https://panel.example.test:2083/cpsess123456/download?file=app.zip';
      await captureSettingsMessage({action:'settings:setSite',origin:'https://panel.example.test:2083',enabled:true}, {url:chrome.runtime.getURL('popup.html')});
      const scripts = await chrome.scripting.getRegisteredContentScripts();
      // Pin the interleaving caused by a confirmation page's concurrent status check.
      await send('status', null);
      await add(url, true, 'app.zip', 'numbered', 'https://panel.example.test:2083/cpsess123456/filemanager#private');
      await add(url, false, 'public.zip');
      let denied = false;
      try { await add('https://ungranted.example.test/private.zip', true); } catch { denied = true; }
      return { sent, denied, scripts };
    })()`, awaitPromise: true, returnByValue: true }, attached.sessionId);
    assert.equal(result.exceptionDetails, undefined, JSON.stringify(result.exceptionDetails));
    const value = result.result.value;
    assert.ok(value.sent.some(entry => entry.action === 'status' && entry.payload === null), 'status is not an add payload');
    const deliveries = value.sent.filter(entry => ['add', 'addWithFolder'].includes(entry.action));
    assert.equal(deliveries.length, 2, 'only the two explicit add calls may deliver');
    assert.ok(deliveries.every(entry => entry.host === 'com.rdlm.native_host' && entry.payload?.items?.length === 1));
    assert.equal(deliveries[0].payload.items[0].headers.Cookie, 'session=CHROME_FIXTURE_ONLY');
    assert.equal(deliveries[0].payload.items[0].headers.Referer,
      'https://panel.example.test:2083/cpsess123456/filemanager');
    assert.deepEqual(deliveries[1].payload.items[0].headers, {});
    assert.equal(value.denied, true);
    const panelScript = value.scripts.find(script => script.id === 'rdlm-cpanel-download');
    assert.equal(panelScript.world, 'MAIN');
    assert.equal(panelScript.runAt, 'document_start');
    assert.ok(panelScript.matches.includes('https://panel.example.test/*'));
    const fixture = await cdp('Target.createTarget', { url: 'about:blank' });
    const tab = await cdp('Target.attachToTarget', { targetId: fixture.targetId, flatten: true });
    let downloadRequests = 0;
    const fixtureHtml = `<button style="width:200px;height:80px" onclick="setTimeout(downloadFile,100)">Download</button>
      <script>function downloadFile() {
        var download_box = document.createElement('iframe');
        download_box.name = 'download_box_' + Math.random();
        download_box.style.display = 'none';
        document.body.appendChild(download_box);
        download_box.src = '/cpsess123456/download?skipencode=1&file=%2Fhome%2Fdemo%2Fapp.zip';
      }</script>`;
    const intercepted = [];
    onEvent = message => {
      if (message.method !== 'Fetch.requestPaused' || message.sessionId !== tab.sessionId) return;
      if (new URL(message.params.request.url).pathname === '/cpsess123456/download') downloadRequests++;
      intercepted.push(cdp('Fetch.fulfillRequest', { requestId: message.params.requestId,
        responseCode: 200, responseHeaders: [{ name: 'Content-Type', value: 'text/html' }],
        body: Buffer.from(fixtureHtml).toString('base64'),
      }, tab.sessionId));
    };
    await cdp('Fetch.enable', { patterns: [{ urlPattern: 'https://panel.example.test:2083/*' }] }, tab.sessionId);
    await cdp('Page.enable', {}, tab.sessionId);
    await cdp('Page.navigate', { url: 'https://panel.example.test:2083/cpsess123456/frontend/jupiter/filemanager/index.html' }, tab.sessionId);
    for (let attempt = 0; attempt < 50; attempt++) {
      const ready = await cdp('Runtime.evaluate', { expression: "document.readyState === 'complete' && !!document.querySelector('button')", returnByValue: true }, tab.sessionId);
      if (ready.result.value) break;
      await new Promise(resolve => setTimeout(resolve, 50));
    }
    await cdp('Input.dispatchMouseEvent', { type: 'mousePressed', x: 40, y: 40, button: 'left', clickCount: 1 }, tab.sessionId);
    await cdp('Input.dispatchMouseEvent', { type: 'mouseReleased', x: 40, y: 40, button: 'left', clickCount: 1 }, tab.sessionId);
    let approvalUrl = '';
    for (let attempt = 0; attempt < 50; attempt++) {
      const targets = await cdp('Target.getTargets');
      approvalUrl = targets.targetInfos.find(target => target.url.startsWith(`chrome-extension://${id}/confirm.html#`))?.url || '';
      if (approvalUrl.startsWith(`chrome-extension://${id}/confirm.html#`)) break;
      await new Promise(resolve => setTimeout(resolve, 50));
    }
    await Promise.all(intercepted);
    assert.ok(approvalUrl.startsWith(`chrome-extension://${id}/confirm.html#`), 'real trusted click and delayed iframe reach RDLM approval');
    assert.equal(downloadRequests, 0, 'no cPanel download request reaches Chrome before approval');
    const sourceState = await cdp('Runtime.evaluate', { expression: 'location.href', returnByValue: true }, tab.sessionId);
    assert.equal(sourceState.result.value, 'https://panel.example.test:2083/cpsess123456/frontend/jupiter/filemanager/index.html');
    const approvalTargets = await cdp('Target.getTargets');
    const approval = approvalTargets.targetInfos.find(target => target.url === approvalUrl);
    const approvalSession = await cdp('Target.attachToTarget', { targetId: approval.targetId, flatten: true });
    let enabled = false;
    for (let attempt = 0; attempt < 50 && !enabled; attempt++) {
      const state = await cdp('Runtime.evaluate', { expression: "typeof initialized !== 'undefined' && initialized && !!document.querySelector('#accept') && !document.querySelector('#accept').disabled", returnByValue: true }, approvalSession.sessionId);
      enabled = state.result.value;
      if (!enabled) await new Promise(resolve => setTimeout(resolve, 50));
    }
    assert.equal(enabled, true);
    for (const theme of ['light', 'dark']) {
      await cdp('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: theme }] }, approvalSession.sessionId);
      await cdp('Emulation.setDeviceMetricsOverride', { width: 360, height: 560, deviceScaleFactor: 1, mobile: false }, approvalSession.sessionId);
      const layout = await cdp('Runtime.evaluate', { expression: 'document.documentElement.scrollWidth <= innerWidth', returnByValue: true }, approvalSession.sessionId);
       assert.equal(layout.result.value, true, `no horizontal overflow at 360px in ${theme} theme`);
      const actions = await cdp('Runtime.evaluate', { expression: `(() => {
        document.querySelector('.advanced').open = true;
        document.querySelector('main').scrollTop = 0;
        return ['accept','chrome','cancel'].every(id => {
          const r = document.getElementById(id).getBoundingClientRect();
          return r.top >= 0 && r.bottom <= innerHeight && r.left >= 0 && r.right <= innerWidth;
        });
      })()`, returnByValue: true }, approvalSession.sessionId);
      assert.equal(actions.result.value, true, `approval actions remain visible with advanced options expanded in ${theme}`);
    }
    await cdp('Runtime.evaluate', { expression: "chrome.permissions.request = async () => true; document.querySelector('#accept').click()", userGesture: true }, approvalSession.sessionId);
    let closed = false;
    for (let attempt = 0; attempt < 50 && !closed; attempt++) {
      const targets = await cdp('Target.getTargets');
      closed = !targets.targetInfos.some(target => target.targetId === approval.targetId);
      if (!closed) await new Promise(resolve => setTimeout(resolve, 50));
    }
    const details = closed ? '' : await cdp('Runtime.evaluate', { expression: "({status: document.querySelector('#status').textContent, phase, initialized, busy, ready: document.readyState})", returnByValue: true }, approvalSession.sessionId);
    assert.equal(closed, true, `approval popup closes after native acknowledgment: ${JSON.stringify(details)}`);
    const frameTrigger = await cdp('Runtime.evaluate', { expression: `(() => {
      const frame = document.createElement('iframe');
      frame.src = 'about:blank';
      frame.addEventListener('load', () => {
        const anchor = frame.contentDocument.createElement('a');
        anchor.download = '';
        anchor.href = 'https://panel.example.test:2083/cpsess123456/download?file=drive-fixture.zip';
        frame.contentDocument.body.appendChild(anchor);
        anchor.click();
      });
      document.body.appendChild(frame);
    })()` }, tab.sessionId);
    assert.equal(frameTrigger.exceptionDetails, undefined);
    let frameApproval;
    for (let attempt = 0; attempt < 50 && !frameApproval; attempt++) {
      const targets = await cdp('Target.getTargets');
      frameApproval = targets.targetInfos.find(target => target.url.startsWith(`chrome-extension://${id}/confirm.html#`));
      if (!frameApproval) await new Promise(resolve => setTimeout(resolve, 50));
    }
    assert.ok(frameApproval, 'about:blank load callback programmatic anchor click opens approval');
    assert.equal(downloadRequests, 0, 'iframe anchor click must not start Chrome file request');
    await cdp('Target.closeTarget', {targetId:frameApproval.targetId});
    const driveRegistration = await cdp('Runtime.evaluate', {expression:"captureSettingsMessage({action:'settings:setSite',origin:'https://drive.google.com',enabled:true},{url:chrome.runtime.getURL('popup.html')})",awaitPromise:true,returnByValue:true},attached.sessionId);
    assert.equal(driveRegistration.exceptionDetails,undefined);
    let driveRequests = 0;
    const driveHtml = `<button style="width:200px;height:80px" onclick="setTimeout(() => {const f=document.createElement('iframe'); f.style.display='none'; document.body.appendChild(f); f.src='https://drive.usercontent.google.com/download?id=fixture&export=download';},100)">Download Drive</button>`;
    const drivePending = [];
    onEvent = message => {
      if (message.method !== 'Fetch.requestPaused' || message.sessionId !== tab.sessionId) return;
      if (new URL(message.params.request.url).hostname === 'drive.usercontent.google.com') driveRequests++;
      drivePending.push(cdp('Fetch.fulfillRequest',{requestId:message.params.requestId,responseCode:200,
        responseHeaders:[{name:'Content-Type',value:'text/html'}],body:Buffer.from(driveHtml).toString('base64')},tab.sessionId));
    };
    await cdp('Fetch.enable',{patterns:[{urlPattern:'https://drive.google.com/*'},{urlPattern:'https://drive.usercontent.google.com/*'}]},tab.sessionId);
    await cdp('Page.navigate',{url:'https://drive.google.com/drive/my-drive'},tab.sessionId);
    for(let attempt=0;attempt<50;attempt++) {
      const ready=await cdp('Runtime.evaluate',{expression:"document.readyState==='complete' && !!document.querySelector('button')",returnByValue:true},tab.sessionId);
      if(ready.result.value) break;
      await new Promise(resolve=>setTimeout(resolve,50));
    }
    await cdp('Input.dispatchMouseEvent',{type:'mousePressed',x:40,y:40,button:'left',clickCount:1},tab.sessionId);
    await cdp('Input.dispatchMouseEvent',{type:'mouseReleased',x:40,y:40,button:'left',clickCount:1},tab.sessionId);
    let driveApproval;
    for(let attempt=0;attempt<50 && !driveApproval;attempt++) {
      const targets=await cdp('Target.getTargets');
      driveApproval=targets.targetInfos.find(target=>target.url.startsWith(`chrome-extension://${id}/confirm.html#`) && target.url.includes('drive.usercontent.google.com'));
      if(!driveApproval) await new Promise(resolve=>setTimeout(resolve,50));
    }
    await Promise.all(drivePending);
    assert.ok(driveApproval,'Drive asynchronous iframe opens RDLM approval');
    assert.equal(driveRequests,0,'Drive endpoint must not reach Chrome download or Save As');
    console.log('Chrome Drive: asynchronous iframe opens approval, zero drive.usercontent.google.com requests. Synthetic page.');
    console.log('Chrome runtime: real HttpOnly cookie, path scope, port 2083, Referer fragment stripped, ungranted host blocked. Native API mocked.');
    console.log('Chrome runtime: trusted click, 100 ms timer, production MAIN iframe hook and ISOLATED bridge; approval opened, zero download endpoint requests. Synthetic HTTPS page.');
  } finally {
    chrome.kill();
    await exited;
    await fs.rm(root, { recursive: true, force: true });
  }
});
