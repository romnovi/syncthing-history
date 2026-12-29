// Generates src/lib/client.ts, see `make client`.
export default {
  client: {
    input: '../openapi.yaml',
    output: {
      target: 'src/lib/client.ts',
      client: 'fetch',
      // Relative, so that the page also works below a path of a reverse proxy.
      baseUrl: 'api',
      override: {
        enumGenerationType: 'union',
        mutator: { path: 'src/lib/request.ts', name: 'request' },
        // Functions return the answer itself; errors are thrown by `request`.
        fetch: { includeHttpResponseReturnType: false },
      },
    },
  },
};
