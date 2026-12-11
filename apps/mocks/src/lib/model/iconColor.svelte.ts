import palettes from './palettes.json';

export type Palette = (typeof palettes)[number];
export { palettes };

/** Future: the icon colour a person picked. Every colour but the first is a paid perk. */
export const iconColor = $state({ id: palettes[0].id, paid: false });

export const palette = (id: string): Palette => palettes.find((p) => p.id === id) ?? palettes[0];
