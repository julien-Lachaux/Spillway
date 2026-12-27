import type { Meta, StoryObj } from "@storybook/vue3-vite";

import LoadGauge from "../../src/components/LoadGauge.vue";
import MeasureCurve from "../../src/components/MeasureCurve.vue";
import { fixed } from "../story";

const meta: Meta = {
  title: "Composants basiques/Meter",
  tags: ["stable", "v1.0.0"],
  parameters: fixed,
};
export default meta;

/** A share of a limit; a full gauge changes colour, and the figures say it too. */
export const Gauge: StoryObj = {
  render: () => ({
    components: { LoadGauge },
    template: `
      <LoadGauge label="Ateliers" :used="2" :limit="4" description="2 ateliers sur 4" />
      <LoadGauge label="Runs" :used="3" :limit="3" description="3 runs sur 3, limite atteinte" />`,
  }),
};

/** A measure over an hour, with its threshold; a missing reading is a gap. */
export const Curve: StoryObj = {
  render: () => ({
    components: { MeasureCurve },
    setup() {
      const wave = (base: number) =>
        Array.from({ length: 30 }, (_, i) => ({
          time: i * 60,
          percent: base + 8 * Math.sin(i / 3),
        })).filter((_, i) => i < 12 || i > 15);
      return { calm: wave(20), high: wave(88) };
    },
    template: `
      <MeasureCurve measure="CPU" environment="dev-1" :value="24" :limit="85" :points="calm" :step="60" />
      <MeasureCurve measure="Mémoire" environment="dev-1" :value="91" :limit="85" :points="high" :step="60" />
      <MeasureCurve measure="Disque" environment="dev-1" :value="100" :limit="85" :points="high" :step="60" />`,
  }),
};
