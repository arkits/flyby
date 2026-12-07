/* OpenGL back end glue for the FLYBY2GL.exe reference: replaces
   impulse/src/win32ogl/iwin32og.c (wgl/window specific) with an offscreen
   CGL context using Apple's software OpenGL renderer, and captures frames
   with glReadPixels at BiSwapBuffers.  iopengl.c and iwinapi.c run as-is. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "windows.h"
#include <OpenGL/OpenGL.h>
#include <OpenGL/gl.h>
#include <OpenGL/glext.h>
#include "impulse.h"

extern int refW, refH, refFrames, frameCount;
extern const char *refOut;
extern void (*refDumpHook)(void);
extern void BiInitOpenGL(long wid, long hei);

HDC BiWndDC = NULL;
long BiWinX, BiWinY;
static CGLContextObj ctx;
static GLuint fbo, rbColor, rbDepth;
static int fbW, fbH;

static void makeFramebuffer(int w, int h)
{
	if (fbo) {
		glDeleteFramebuffersEXT(1, &fbo);
		glDeleteRenderbuffersEXT(1, &rbColor);
		glDeleteRenderbuffersEXT(1, &rbDepth);
	}
	glGenFramebuffersEXT(1, &fbo);
	glBindFramebufferEXT(GL_FRAMEBUFFER_EXT, fbo);
	glGenRenderbuffersEXT(1, &rbColor);
	glBindRenderbufferEXT(GL_RENDERBUFFER_EXT, rbColor);
	glRenderbufferStorageEXT(GL_RENDERBUFFER_EXT, GL_RGBA8, w, h);
	glFramebufferRenderbufferEXT(GL_FRAMEBUFFER_EXT, GL_COLOR_ATTACHMENT0_EXT, GL_RENDERBUFFER_EXT, rbColor);
	glGenRenderbuffersEXT(1, &rbDepth);
	glBindRenderbufferEXT(GL_RENDERBUFFER_EXT, rbDepth);
	glRenderbufferStorageEXT(GL_RENDERBUFFER_EXT, GL_DEPTH_COMPONENT24, w, h);
	glFramebufferRenderbufferEXT(GL_FRAMEBUFFER_EXT, GL_DEPTH_ATTACHMENT_EXT, GL_RENDERBUFFER_EXT, rbDepth);
	fbW = w;
	fbH = h;
}

static void glDump(void)
{
	int x, y;
	unsigned char *px = malloc((size_t)fbW * fbH * 4);
	FILE *fp = fopen(refOut, "wb");
	glReadPixels(0, 0, fbW, fbH, GL_RGBA, GL_UNSIGNED_BYTE, px);
	fprintf(fp, "P6\n%d %d\n255\n", refW, refH);
	for (y = 0; y < refH; y++) {
		unsigned char *row = px + (size_t)(fbH - 1 - y) * fbW * 4;
		for (x = 0; x < refW; x++) fwrite(row + x * 4, 1, 3, fp);
	}
	fclose(fp);
	free(px);
	printf("wrote %s: %d frames\n", refOut, frameCount);
}

HPALETTE BiWinCreatePalette(HDC dc)
{
	CGLPixelFormatAttribute attr[] = {
		kCGLPFARendererID, (CGLPixelFormatAttribute)kCGLRendererGenericFloatID,
		kCGLPFAColorSize, (CGLPixelFormatAttribute)24,
		kCGLPFADepthSize, (CGLPixelFormatAttribute)24,
		(CGLPixelFormatAttribute)0
	};
	CGLPixelFormatObj pf;
	GLint n;
	if (CGLChoosePixelFormat(attr, &pf, &n) != kCGLNoError || pf == NULL) {
		fprintf(stderr, "CGLChoosePixelFormat failed\n");
		exit(1);
	}
	CGLCreateContext(pf, NULL, &ctx);
	CGLDestroyPixelFormat(pf);
	CGLSetCurrentContext(ctx);
	makeFramebuffer(32, 32);
	BiInitOpenGL(32, 32);
	refDumpHook = glDump;
	return NULL;
}

void BiWinPlug(HDC dc, long wid, long hei, int bitPerPix)
{
	if (ctx == NULL) BiWinCreatePalette(dc);
	BiWinX = wid;
	BiWinY = hei;
	if (wid != fbW || hei != fbH) makeFramebuffer((int)wid, (int)hei);
	glViewport(0, 0, wid, hei);
	BiWndDC = dc;
}

void BiWinUnplug(void) {}
void BiWinSetFontHandle(HFONT fnt) {}
void BiGetWindowSize(long *wid, long *hei) { *wid = BiWinX; *hei = BiWinY; }

void BiGetStdProjection(BIPROJ *prj)
{
	long wid, hei;
	BiGetWindowSize(&wid, &hei);
	prj->lx = wid;
	prj->ly = hei;
	prj->cx = wid / 2;
	prj->cy = hei / 2;
	prj->magx = (real)wid / (real)1.41421356;
	prj->magy = prj->magx;
	prj->nearz = (real)2.5;
	prj->farz = (real)10000.0;
}

void BiSwapBuffers(void)
{
	glFlush();
	frameCount++;
	if (frameCount >= refFrames) {
		glDump();
		exit(0);
	}
}

void BiMemoryInitialize(void) {}
void *BiMalloc(size_t uni) { return malloc(uni); }
void BiFree(void *ptr) { free(ptr); }
void BiGetColor(BICOLOR *col, BIPOINTS *s) {}
void BiGetColorArray(BICOLOR *col, BIPOINTS *s1, BIPOINTS *s2) {}
void BiConstrainFileName(char neo[], char org[])
{
	int i;
	if (neo != org) strcpy(neo, org);
	for (i = 0; neo[i] != 0; i++) {
		if ((i != 1 && neo[i] == ':') || neo[i] == '\\') neo[i] = '/';
	}
}
