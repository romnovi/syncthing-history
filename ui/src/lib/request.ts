/**
 * Sends a request for the generated client. Returns the answer, or throws an
 * error with a message for the user.
 */
export async function request<T>(url: string, options?: RequestInit): Promise<T> {
  let response: Response;
  try {
    response = await fetch(url, options);
  } catch (error) {
    if (options?.signal?.aborted) throw error;
    throw new Error('The server cannot be reached.');
  }
  if (!response.ok) {
    const body = await response.json().catch(() => null);
    throw new Error(body?.error ?? `The server answered ${response.status}.`);
  }
  const text = await response.text();
  return (text ? JSON.parse(text) : undefined) as T;
}
