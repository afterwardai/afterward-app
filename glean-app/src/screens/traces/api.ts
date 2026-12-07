import { call } from "../../api";

/** `traces.<method>` in the Rust core. In a plain browser the sample thunk answers instead. */
export const tr = <T,>(method: string, args: unknown, sample: () => T) => call<T>("traces", method, args, sample);
