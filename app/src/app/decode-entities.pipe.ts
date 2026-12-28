import { Pipe, PipeTransform } from '@angular/core';
import { decodeHtmlEntities } from './html-entities';

/** Shows author-written text as plain text. Interpolate the result; never bind it as HTML. */
@Pipe({ name: 'decodeEntities' })
export class DecodeEntitiesPipe implements PipeTransform {
  transform(text: string): string {
    return decodeHtmlEntities(text);
  }
}
