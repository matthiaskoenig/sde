import { createSde } from "../js/loader.mjs";

try {
  const engine = await createSde();
  self.onmessage = ({ data }) => {
    try {
      postMessage({ result: engine.simulate(data) });
    } catch (error) {
      postMessage({ error: error.message });
    }
  };
  postMessage({ ready: true, version: engine.about().version });
} catch (error) {
  postMessage({ error: error.message });
}
