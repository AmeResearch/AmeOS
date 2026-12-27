# SPDX-License-Identifier: BSD-2-Clause

KMOD=	ame_led
SRCS=	ame_led_shim.c
OBJS+=	ame_led_rs.o
CLEANFILES+=	ame_led_rs.o
RUSTC?=	rustc
RUST_TARGET?=	x86_64-unknown-none

.include <bsd.kmod.mk>

ame_led_rs.o: ${.CURDIR}/src/lib.rs
	${RUSTC} --target ${RUST_TARGET} --crate-type=lib --emit=obj \
	    --edition=2021 -O -C panic=abort -C code-model=kernel \
	    -C relocation-model=static -C force-unwind-tables=no \
	    -C llvm-args=-disable-memcpy-idiom \
	    -C llvm-args=-max-store-memcpy=256 \
	    -C llvm-args=-max-store-memset=256 \
	    --cfg kmod ${.CURDIR}/src/lib.rs -o ${.TARGET}
