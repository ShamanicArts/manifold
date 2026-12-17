#import <AudioToolbox/AudioToolbox.h>
#import <AVFoundation/AVFoundation.h>

#include "manifold_auv3.h"

NS_ASSUME_NONNULL_BEGIN

@interface ManifoldAUAudioUnit : AUAudioUnit

@property (nonatomic, readonly, nullable) ManifoldAuv3 *engineHandle;
@property (nonatomic, readonly) BOOL isInstrument;

@end

NS_ASSUME_NONNULL_END
