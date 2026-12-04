
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>
#include "tonegen.h"
#include "whirl.h"
#include "overdrive.h"
#include "reverb.h"
#include "state.h"
#include "global_inst.h"

double SampleRateD = 48000.0;
int SampleRateI = 48000;



static void wr_le16(FILE* f, int v){ fputc(v&255,f); fputc((v>>8)&255,f); }
static void wr_le32(FILE* f, unsigned v){ fputc(v&255,f); fputc((v>>8)&255,f); fputc((v>>16)&255,f); fputc((v>>24)&255,f); }

static void write_wav(const char* path, const float* l, const float* r, size_t n, int sr) {
	FILE* f = fopen(path, "wb"); if (!f) { perror(path); exit(1); }
	size_t data = n * 2 * 2;
	fwrite("RIFF", 1, 4, f); wr_le32(f, 36 + data); fwrite("WAVEfmt ", 1, 8, f);
	wr_le32(f, 16); wr_le16(f, 1); wr_le16(f, 2); wr_le32(f, sr);
	wr_le32(f, sr * 4); wr_le16(f, 4); wr_le16(f, 16);
	fwrite("data", 1, 4, f); wr_le32(f, data);
	for (size_t i = 0; i < n; i++) {
		float s[2] = { l[i], r[i] };
		for (int c = 0; c < 2; c++) {
			double v = s[c]; if (v > 1.0) v = 1.0; if (v < -1.0) v = -1.0;
			int q = (int)lrint(v * 32767.0); wr_le16(f, q & 0xffff);
		}
	}
	fclose(f);
}

int main(int argc, char** argv) {
	const char* out = argc > 1 ? argv[1] : "oracle.wav";
	const double dur = argc > 2 ? atof(argv[2]) : 4.0;
	const int sr = 48000;
	SampleRateD = sr; SampleRateI = sr;

	b_instance inst;
	memset(&inst, 0, sizeof(inst));
	inst.state  = allocRunningConfig();
	inst.midicfg = allocMidiCfg(inst.state);
	inst.synth  = allocTonegen();
	inst.whirl  = allocWhirl();
	inst.preamp = allocPreamp();
	inst.reverb = allocReverb();
	struct b_tonegen* tg = inst.synth;
	struct b_whirl*   wh = inst.whirl;
	struct b_preamp*  pa = inst.preamp;
	struct b_reverb*  rv = inst.reverb;
	unsigned int dbUpper[9] = { 8,8,8,0,0,0,0,0,0 };

	initToneGenerator(tg, inst.midicfg);
	initVibrato(tg, inst.midicfg);
	initPreamp(pa, inst.midicfg);
	initReverb(rv, inst.midicfg, SampleRateD);
	initWhirl(wh, inst.midicfg, SampleRateD);
	setDrawBars(&inst, 0, dbUpper);
	setVibratoUpper(tg, 1);

	const size_t total = (size_t)(dur * sr);
	const size_t bs = 64;
	float* bufA = calloc(bs, sizeof(float));
	float* bufB = calloc(bs, sizeof(float));
	float* bufC = calloc(bs, sizeof(float));
	float* outL = calloc(total, sizeof(float));
	float* outR = calloc(total, sizeof(float));

	size_t pos = 0;
	int chord[3] = { 48, 52, 55 }; /* C3 E3 G3 */
	int on = 0, off = 0;
	while (pos < total) {
		size_t n = bs; if (pos + n > total) n = total - pos;
		/* key events at sample boundaries */
		if (!on && pos >= (size_t)(0.10 * sr)) { for (int i=0;i<3;i++) oscKeyOn(tg, chord[i], chord[i] - 36); on = 1; }
		if (!off && pos >= (size_t)(1.60 * sr)) { for (int i=0;i<3;i++) oscKeyOff(tg, chord[i], chord[i] - 36); off = 1; }
		if (pos >= (size_t)(2.00 * sr) && on == 1) { for (int i=0;i<3;i++) oscKeyOn(tg, chord[i], chord[i] - 36); on = 2; }

		oscGenerateFragment(tg, bufA, n);
		preamp(pa, bufA, bufB, n);
		reverb(rv, bufB, bufC, n);
		whirlProc(wh, bufC, outL + pos, outR + pos, n);
		pos += n;
	}
	write_wav(out, outL, outR, total, sr);
	fprintf(stderr, "wrote %s (%zu frames)\n", out, total);
	return 0;
}
