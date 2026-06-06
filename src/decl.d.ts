declare module "@tauri-apps/plugin-dialog" {
  export function open(options?: any): Promise<string | string[] | null>;
}

declare module "*.png" {
  const value: string;
  export default value;
}
