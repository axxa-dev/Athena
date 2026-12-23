// The beat of the icon in the tab. A page in the background may not count so often; a worker may.
onmessage = ({ data }) => setInterval(() => postMessage(0), data);
