// The relay on this PC, for tests of the real app. Nothing leaves the PC: a pretend Google prints
// what the real one would receive. Start it with: node tests/local-relay.mjs [port]
import { createServer } from 'node:http';
import { buffer } from 'node:stream/consumers';
import { relay } from '../src/usage.ts';

const port = Number(process.argv[2] ?? 5055);
const counter = { day: '', count: 0 };

async function pretendGoogle(_address, { body }) {
  console.log(JSON.stringify(JSON.parse(body), null, 2));
  return new Response(null, { status: 204 });
}

function answer({ method, headers }, rawBody) {
  let body;
  try {
    body = rawBody.length ? JSON.parse(rawBody) : {};
  } catch {
    return 400; // The platform refuses a body that is no JSON before the function runs.
  }
  return relay(
    { method, headers, body, rawBody },
    {
      settings: { isOn: true, measurementId: 'G-LOCAL', apiSecret: 'local' },
      now: Date.now,
      counter,
      fetch: pretendGoogle,
      logFailure: () => console.log('An event did not reach Google.'),
    },
  );
}

const server = createServer(async (request, response) => {
  const rawBody = await buffer(request);
  const status = await answer(request, rawBody);
  console.log(`${new Date().toLocaleTimeString('en-GB')} ${request.method}: ${status}`);
  if (status === 400) console.log(`Refused: ${rawBody}`);
  response.writeHead(status).end();
});

server.listen(port, '127.0.0.1', () => {
  console.log(`Set SNOWMAN_USAGE_URL to http://127.0.0.1:${port}/usage`);
});
