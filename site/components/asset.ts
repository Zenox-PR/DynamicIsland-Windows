/** A file of `public/`, under the sub-path the site is served from. */
export const asset = (file: string) => `${process.env.NEXT_PUBLIC_BASE_PATH || ''}/${file}`;
export const route = (path: string) => `${process.env.NEXT_PUBLIC_BASE_PATH || ''}${path}`;
