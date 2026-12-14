import http from 'node:http';
import { Laya } from '@receptron/laya';
import { buildLayaInputs, toKronisResponse } from './decision.mjs';

const PORT = Number(process.env.KRONIS_SYSTEMONE_PORT ?? 8090);
const HOST = process.env.KRONIS_SYSTEMONE_HOST ?? '0.0.0.0';
const MAX_BODY_BYTES = 256 * 1024;

let layaInstance = null;
let loadPromise = null;
let loadError = null;
let queueTail = Promise.resolve();

function getLaya() {
  if (layaInstance) return Promise.resolve(layaInstance);
  if (loadPromise) return loadPromise;

  const opts = {
    executionProviders: (process.env.KRONIS_LAYA_EP ?? 'cpu')
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean),
    sessionOptions: {
      intraOpNumThreads: Number(process.env.KRONIS_LAYA_THREADS ?? 4),
    },
  };
  if (process.env.KRONIS_LAYA_MODEL_DIR) {
    opts.modelDir = process.env.KRONIS_LAYA_MODEL_DIR;
  }
  if (process.env.KRONIS_LAYA_SUBFOLDER) {
    opts.subfolder = process.env.KRONIS_LAYA_SUBFOLDER;
  }

  loadError = null;
  loadPromise = Laya.load(opts)
    .then((inst) => {
      layaInstance = inst;
      console.log(`[kronis-systemone] Loaded Laya ONNX from ${inst.modelDir}`);
      return inst;
    })
    .catch((err) => {
      loadError = err instanceof Error ? err.message : String(err);
      loadPromise = null;
      console.error('[kronis-systemone] Failed to load Laya:', loadError);
      throw err;
    });

  return loadPromise;
}

function enqueue(fn) {
  const run = queueTail.then(fn, fn);
  queueTail = run.catch(() => {});
  return run;
}

function sendJson(res, status, body) {
  const payload = JSON.stringify(body);
  res.writeHead(status, {
    'content-type': 'application/json; charset=utf-8',
    'content-length': Buffer.byteLength(payload),
  });
  res.end(payload);
}

function readJsonBody(req) {
  return new Promise((resolve, reject) => {
    const chunks = [];
    let bytes = 0;
    req.on('data', (chunk) => {
      bytes += chunk.length;
      if (bytes > MAX_BODY_BYTES) {
        reject(new Error('Request body too large'));
        req.destroy();
        return;
      }
      chunks.push(chunk);
    });
    req.on('end', () => {
      try {
        resolve(JSON.parse(Buffer.concat(chunks).toString('utf8')));
      } catch (e) {
        reject(e);
      }
    });
    req.on('error', reject);
  });
}

const server = http.createServer(async (req, res) => {
  const url = req.url?.split('?')[0] ?? '/';
  if (req.method === 'GET' && url === '/health') {
    sendJson(res, 200, {
      ok: loadError === null,
      ready: layaInstance !== null,
      loading: loadPromise !== null && layaInstance === null,
      error: loadError,
      model: 'receptron/laya-onnx',
      model_dir: layaInstance?.modelDir ?? null,
    });
    return;
  }

  if (req.method === 'POST' && url === '/v1/systemone') {
    let body;
    try {
      body = await readJsonBody(req);
    } catch (err) {
      sendJson(res, 400, { error: err instanceof Error ? err.message : 'Invalid JSON' });
      return;
    }

    const prepared = buildLayaInputs(body);
    if (!prepared) {
      sendJson(res, 200, {
        choice: 'unknown',
        confidence: 0,
        scores: [],
        model_version: 'laya-onnx',
        evidence: ['laya:no_valid_choices'],
      });
      return;
    }

    try {
      const model = await getLaya();
      const t0 = Date.now();
      const result = await enqueue(() =>
        model.systemOne(prepared.compactState, prepared.questions)
      );
      const out = toKronisResponse(result, result?.model ?? 'laya-onnx');
      out.evidence.push(`latency_ms:${Date.now() - t0}`);
      sendJson(res, 200, out);
    } catch (err) {
      sendJson(res, 503, {
        error: err instanceof Error ? err.message : String(err),
      });
    }
    return;
  }

  sendJson(res, 404, { error: 'Not found' });
});

server.listen(PORT, HOST, () => {
  console.log(`[kronis-systemone] Listening on http://${HOST}:${PORT}`);
  if (process.env.KRONIS_LAYA_EAGER !== '0') {
    getLaya().catch(() => {});
  }
});

for (const sig of ['SIGINT', 'SIGTERM']) {
  process.on(sig, async () => {
    server.close();
    if (layaInstance) {
      await layaInstance.close().catch(() => {});
    }
    process.exit(0);
  });
}
