export const VIRTUAL = 'https://vault.substore.internal';
export const invoke = (command, args = {}) =>
  window.__TAURI_INTERNALS__.invoke(command, args);

// Bind a document to the backend it opened. Pending requests from an old
// document must never be replayed against a newly selected backend.
let profile;
function activeProfile() {
  return (profile ??= invoke('list_backends').then(
    (rows) => rows.find((row) => row.isActive)?.id,
  ));
}

export function resetActiveProfileCache() {
  profile = undefined;
}

export function relativeTarget(address) {
  let url;
  try {
    url = new URL(address, VIRTUAL);
  } catch {
    return null;
  }
  if (url.origin !== VIRTUAL || url.username || url.password || url.hash)
    return null;
  return url.pathname + url.search;
}

function serializeBody(data) {
  if (data === undefined || data === null) return null;
  if (typeof data === 'string') return data;
  if (data instanceof ArrayBuffer) return new TextDecoder().decode(data);
  if (ArrayBuffer.isView(data)) return new TextDecoder().decode(data);
  return JSON.stringify(data);
}

async function forward(request) {
  const id = await activeProfile();
  if (!id) throw new Error('尚未配置后端连接，请先添加后端');
  const { status, headers, body } = await invoke('proxy_request', {
    id,
    payload: request,
  });
  return new Response(
    [204, 205, 304].includes(status) || request.method === 'HEAD' ? null : body,
    { status, headers },
  );
}

export function installTransport(axios) {
  const nativeFetch = window.fetch.bind(window);
  window.fetch = async (input, init) => {
    const req = new Request(input, init);
    const target = relativeTarget(req.url);
    if (target === null) return nativeFetch(input, init);
    req.signal.throwIfAborted?.();
    return forward({
      method: req.method,
      relativePathAndQuery: target,
      headers: Object.fromEntries(req.headers),
      body: req.body ? await req.text() : null,
    });
  };
  const nativeAdapter = axios.defaults?.adapter;
  if (axios.defaults) {
    axios.defaults.adapter = async (config) => {
      const address = new URL(
        axios.getUri(config),
        config.baseURL || globalThis.location?.href || VIRTUAL,
      );
      const target = relativeTarget(address);
      if (target === null) return nativeAdapter(config);
      config.cancelToken?.throwIfRequested();
      if (config.signal?.aborted) throw new axios.CanceledError();
      const response = await forward({
        method: (config.method || 'get').toUpperCase(),
        relativePathAndQuery: target,
        headers: Object.fromEntries(
          Object.entries(config.headers || {}).filter(
            ([, v]) => typeof v === 'string',
          ),
        ),
        body: serializeBody(config.data),
      });
      const data =
        config.responseType === 'blob'
          ? await response.blob()
          : config.responseType === 'arraybuffer'
            ? await response.arrayBuffer()
            : await response.text();
      const result = {
        data,
        status: response.status,
        statusText: response.statusText,
        headers: Object.fromEntries(response.headers),
        config,
        request: {},
      };
      if (config.validateStatus && !config.validateStatus(result.status)) {
        const code =
          result.status >= 500
            ? axios.AxiosError.ERR_BAD_RESPONSE || 'ERR_BAD_RESPONSE'
            : axios.AxiosError.ERR_BAD_REQUEST || 'ERR_BAD_REQUEST';
        throw new axios.AxiosError(
          `Request failed with status code ${result.status}`,
          code,
          config,
          {},
          result,
        );
      }
      return result;
    };
  }
}

export async function copyVirtual(text) {
  if (!text || !text.startsWith(VIRTUAL + '/')) return false;
  const id = await activeProfile();
  if (!id) throw new Error('尚未选择后端');
  await invoke('copy_link', {
    id,
    relative: relativeTarget(text),
  });
  return true;
}

export async function saveDownloadedBlob(response, fallbackFilename) {
  if (!response || response.status < 200 || response.status >= 300) {
    throw new Error(`HTTP ${response?.status || 0}`);
  }
  const disposition = response.headers?.['content-disposition'] || '';
  const matched = disposition.match(/filename\*?=(?:UTF-8''|")?([^";]+)/i)?.[1];
  let name = fallbackFilename || 'sub-store_data.json';
  if (matched) {
    try {
      name = decodeURIComponent(matched);
    } catch {
      name = matched;
    }
  }
  const blob =
    response.data instanceof Blob
      ? response.data
      : new Blob([
          typeof response.data === 'string'
            ? response.data
            : JSON.stringify(response.data ?? ''),
        ]);
  const bytes = Array.from(new Uint8Array(await blob.arrayBuffer()));
  return invoke('save_blob', { name, data: bytes });
}

export async function fetchSubscription(url, ua = '') {
  const id = await activeProfile();
  if (!id) throw '请先选择后端';
  return invoke('fetch_subscription', { id, url: url.trim(), ua: ua || '' });
}

export async function fetchIconCollection(url) {
  const id = await activeProfile();
  if (!id) throw new Error('请先选择后端');
  return invoke('fetch_icon_collection', { id, url });
}

export async function previewDownload(url) {
  const target = relativeTarget(url);
  if (!url.startsWith(VIRTUAL + '/') || !/^\/(download|share)\//.test(target || ''))
    throw new Error('预览地址无效');
  const response = await forward({
    method: 'GET',
    relativePathAndQuery: target,
    headers: {},
    body: null,
  });
  if (!response.ok) throw new Error(`预览失败（HTTP ${response.status}），请检查订阅和输出格式。`);
  const text = await response.text();
  if (!text.trim()) throw new Error('当前格式没有可预览的节点。');
  return text;
}
